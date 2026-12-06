// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Which profile is in force, and the click that changes it (F-042).
//!
//! A box with the profiles to choose from, the one asked for shown while
//! the switch is on its way. Choosing one puts `profiles.activate` to the
//! service through the bridge's desk; the service tells every window of the change,
//! this one included, so the box follows the stored configuration as it is
//! read again (`config.changed`, `fetch_profiles` in `bridge.rs`). What came
//! of it is a receipt: the profile in force, with a warning where it
//! regulates nothing, or why it was not switched.
//!
//! **The box is a list of choices, drawn**: an edge of `line_strong` with
//! a corner of 4, `bg_sunken`, the name at `size::TEXT` and the menu's
//! chevron at the right; as wide as its longest name. Its list opens under
//! it on a press, Space or Enter, and the arrow keys step through the
//! profiles while it is shut, as a list of choices does on Windows; Escape
//! and a
//! press beside it close the list.
//!
//! The warning that the profile regulates nothing offers "Rückgängig": back to
//! the profile in force when the switch was asked for, through this same
//! switch, with a receipt of its own - and nothing where no profile was in
//! force before.

use egui::{
    CornerRadius, CursorIcon, Id, Key, Order, Painter, Pos2, Rect, Sense, Shape, Stroke,
    StrokeKind, Ui, pos2, vec2,
};
use hwcockpit_config::Profile;
use hwcockpit_ipc::methods::{self, Nothing};

use crate::components::explain;
use crate::look::{self, Palette, size};
use crate::requests::{Answer, Reply, Requests};
use crate::shell::State;
use crate::shell::access::Told;
use crate::shell::focus::Ring;
use crate::shell::text::{Face, Text, line_height};
use crate::shell::toasts::{Does, ToastAction, ToastKind, Toasts};
use crate::shell::{layer, snapped};
use crate::words::Words;

/// The box's height: 3 px of padding above and below a line of the face's
/// own height at 12 px, and its edge - measured 26 on 2026-10-30.
pub(crate) const HEIGHT: f32 = 26.0;

/// The padding beside the name (6 px) and the edge.
const PAD_X: f32 = look::SPACE[2];
const EDGE: f32 = 1.0;

/// Where the box begins its name inside its padding, and the room it keeps
/// at the right for its chevron: the box measured 103 px wide round
/// "Ausgewogen" (68.81 px at 12 px) on 2026-10-30, its padding
/// and edge taken off, and the name stood 4 px further in than the padding
/// in the pictures.
const INSET: f32 = 4.0;
const ARROW_ROOM: f32 = 16.19;

/// The gap between the box and the mark beside it (6 px).
const MARK_GAP: f32 = look::SPACE[2];

/// What the switch keeps from frame to frame.
#[derive(Debug, Clone, Default)]
pub(crate) struct Kept {
    /// The profile asked for while the switch is on its way: its
    /// identifier, its name, and whether it regulates nothing.
    pub(crate) pending: Option<(String, String, bool)>,
    /// The profile in force as the window last read the configuration, the
    /// same three: set by the frame each time it is
    /// drawn (`in_force`).
    pub(crate) in_force: Option<(String, String, bool)>,
    /// What "Rückgängig" goes back to: the profile in force when the switch on
    /// its way was asked for, read before anything changed.
    before: Option<(String, String, bool)>,
    /// Whether the list under the box is open.
    pub(crate) open: bool,
}

/// The profile in force in a configuration: its identifier, its name and
/// whether it regulates nothing; nothing where none is.
pub(crate) fn in_force(
    config: Option<&hwcockpit_config::Config>,
) -> Option<(String, String, bool)> {
    let config = config?;
    let active = config.active_profile.as_deref()?;
    config
        .profiles
        .iter()
        .find(|profile| profile.id == active)
        .map(|profile| {
            (
                profile.id.clone(),
                profile.name.clone(),
                decides_nothing(profile),
            )
        })
}

/// Whether the box may be used: the right "Bedienen", and a profile to
/// choose; otherwise it is drawn and told as disabled.
pub(crate) fn usable(profiles: &[Profile], can_operate: bool) -> bool {
    can_operate && !profiles.is_empty()
}

/// Whether the mark that says why stands beside the box: only where the
/// right is what is missing - without a service the sentence about the
/// right would be untrue (`hold`).
pub(crate) fn held(connected: bool, can_operate: bool) -> bool {
    connected && !can_operate
}

/// Whether a profile leaves every output to its hardware.
pub(crate) fn decides_nothing(profile: &Profile) -> bool {
    profile
        .assignments
        .values()
        .all(|mode| matches!(mode, hwcockpit_config::Mode::Auto))
}

/// Puts a profile in force: nothing while one is
/// on its way, or where it already is.
pub(crate) fn activate(
    kept: &mut Kept,
    profile: &Profile,
    active: Option<&str>,
    requests: &mut Requests,
) {
    if active == Some(profile.id.as_str()) {
        return;
    }
    ask(
        kept,
        &profile.id,
        &profile.name,
        decides_nothing(profile),
        requests,
    );
}

/// Puts the profile `id` named `name` to the service, unless a switch is
/// on its way; `nothing` is whether it regulates nothing, for the receipt.
/// The palette's line comes here as well (`Run::Profile`).
pub(crate) fn ask(kept: &mut Kept, id: &str, name: &str, nothing: bool, requests: &mut Requests) {
    if kept.pending.is_some() {
        return;
    }
    kept.before.clone_from(&kept.in_force);
    kept.pending = Some((id.to_owned(), name.to_owned(), nothing));
    requests.ask::<methods::ProfilesActivate>(
        &hwcockpit_ipc::ProfileActivate {
            profile: id.to_owned(),
        },
        Reply::Activated,
    );
}

/// What came of putting a profile in force (`activate`). Refused, a
/// receipt that says why at once. Put in force, what is stored is read
/// first (`stored.refresh()`): the service tells this window as well, but
/// its word may come after the answer, and for that moment the old profile
/// would stand with nothing on its way - so the switch stays on its way
/// until the read is answered, and the receipt names the profile as it is
/// stored ([`read`]).
pub(crate) fn answered(
    kept: &mut Kept,
    answer: &Answer,
    requests: &mut Requests,
    toasts: &mut Toasts,
    now: f64,
    words: &dyn Words,
) {
    if kept.pending.is_none() {
        return;
    }
    match answer {
        Ok(_) => requests.ask::<methods::ConfigGet>(&Nothing {}, Reply::ActivatedRead),
        Err(_) => receipt(kept, answer, None, toasts, now, words),
    }
}

/// What is stored, read after a switch: the receipt, with the profile's
/// name and what it regulates as they are stored, or as the switch had them
/// where the read failed or the profile is not there - a read that failed
/// keeps what is known.
pub(crate) fn read(
    kept: &mut Kept,
    answer: &Answer,
    toasts: &mut Toasts,
    now: f64,
    words: &dyn Words,
) {
    let stored = answer.as_ref().ok().and_then(|value| {
        serde_json::from_value::<hwcockpit_ipc::ConfigResult>(value.clone()).ok()
    });
    receipt(
        kept,
        &Ok(serde_json::Value::Null),
        stored.as_ref(),
        toasts,
        now,
        words,
    );
}

/// The receipt of a switch (`activate`'s `toasts.show`): a warning where
/// the profile regulates nothing, with the way back on it; a plain receipt
/// otherwise; a failure that stays where it was refused.
fn receipt(
    kept: &mut Kept,
    answer: &Answer,
    stored: Option<&hwcockpit_ipc::ConfigResult>,
    toasts: &mut Toasts,
    now: f64,
    words: &dyn Words,
) {
    let Some((id, name, nothing)) = kept.pending.take() else {
        return;
    };
    let (name, nothing) = stored
        .and_then(|stored| {
            stored
                .config
                .profiles
                .iter()
                .find(|profile| profile.id == id)
        })
        .map_or((name, nothing), |profile| {
            (profile.name.clone(), decides_nothing(profile))
        });
    let before = kept.before.take();
    match answer {
        // Handing every fan to its board should not come as a surprise - and
        // where it was one, the way back is on the warning itself: a switch
        // like any other, through this same switch. Nothing to go back to where
        // no profile was in force before.
        Ok(_) if nothing => {
            let undo = before.map(|(id, name, nothing)| {
                ToastAction::new(words.undo(), Does::Activate { id, name, nothing })
            });
            toasts.offer(
                ToastKind::Warn,
                &words.profile_switched(&name),
                Some(words.profile_regulates_nothing()),
                undo,
                now,
            );
        }
        Ok(_) => {
            toasts.show(
                ToastKind::Ok,
                &words.profile_switched(&name),
                Some(words.profile_switched_why()),
                now,
            );
        }
        Err(failure) => {
            toasts.show(
                ToastKind::Crit,
                words.profile_not_switched(),
                Some(&words.profile_refusal(&failure.code.to_string())),
                now,
            );
        }
    }
}

/// How wide the box is: its longest name, its padding, its edge and the
/// chevron's room.
fn box_width(painter: &Painter, profiles: &[Profile], palette: &Palette) -> f32 {
    let widest = profiles
        .iter()
        .map(|profile| {
            Text::new(
                painter,
                &profile.name,
                Face::Body,
                size::TEXT,
                0.0,
                palette.ink,
            )
            .width()
        })
        .fold(0.0, f32::max);
    widest + 2.0 * (PAD_X + EDGE) + INSET + ARROW_ROOM
}

/// How wide the switch is, the mark beside it included where it has one.
pub(crate) fn width(
    painter: &Painter,
    profiles: &[Profile],
    connected: bool,
    can_operate: bool,
    palette: &Palette,
) -> f32 {
    let mark = if held(connected, can_operate) {
        MARK_GAP + explain::glyph(size::TEXT)
    } else {
        0.0
    };
    box_width(painter, profiles, palette) + mark
}

/// Draws the switch with its top left at `at`.
#[expect(
    clippy::too_many_arguments,
    reason = "the profiles, which is in force, what may be done and the frame's state"
)]
#[expect(
    clippy::too_many_lines,
    reason = "the field, its list and its keys, in the document's order"
)]
pub(crate) fn show(
    ui: &Ui,
    id: Id,
    at: Pos2,
    kept: &mut Kept,
    profiles: &[Profile],
    active: Option<&str>,
    connected: bool,
    can_operate: bool,
    palette: &Palette,
    state: &mut State,
) {
    let painter = ui.painter();
    let width = box_width(painter, profiles, palette);
    let rect = Rect::from_min_size(at, vec2(width, HEIGHT));
    let enabled = usable(profiles, can_operate);
    let response = ui.interact(
        rect,
        id,
        if enabled {
            Sense::click()
        } else {
            Sense::hover()
        },
    );
    let response = if enabled {
        response.on_hover_cursor(CursorIcon::Default)
    } else {
        response.on_hover_cursor(CursorIcon::NotAllowed)
    };
    let focused = if enabled {
        state.focus.stop(ui, &response, Ring::around(rect, 4.0))
    } else {
        false
    };
    // What the box shows: the profile asked for while a switch is on its way.
    let shown: Option<String> = kept
        .pending
        .as_ref()
        .map(|(id, _, _)| id.clone())
        .or_else(|| active.map(str::to_owned));
    let shown = shown.as_deref();
    let at_index = profiles
        .iter()
        .position(|profile| Some(profile.id.as_str()) == shown);
    let name = at_index.and_then(|at| profiles.get(at)).map_or_else(
        || crate::words::shared::MISSING.to_owned(),
        |profile| profile.name.clone(),
    );

    // `active_profile`, a list of the profiles; its value the one shown, as
    // a combo box is read with the option it stands on.
    Told::new(egui::Role::ComboBox)
        .named(state.speech.active_profile())
        .value(&name)
        .expanded(kept.open)
        .popup(egui::accesskit::HasPopup::Listbox)
        .disabled(!enabled)
        .on(ui, &response);

    if enabled && response.clicked() {
        kept.open = !kept.open;
    }
    if enabled && focused && !kept.open {
        let (down, up, opens) = ui.input(|input| {
            (
                input.key_pressed(Key::ArrowDown),
                input.key_pressed(Key::ArrowUp),
                input.key_pressed(Key::Space) || input.key_pressed(Key::Enter),
            )
        });
        if opens {
            kept.open = true;
        } else if down || up {
            let next = match (at_index, down) {
                (Some(at), true) => (at + 1).min(profiles.len() - 1),
                (Some(at), false) => at.saturating_sub(1),
                (None, _) => 0,
            };
            if let Some(profile) = profiles.get(next) {
                activate(kept, profile, active, &mut state.requests);
            }
        }
    }

    // The box, faded to 45 % where it may not be used.
    let fade = |colour: egui::Color32| {
        if enabled {
            colour
        } else {
            colour.gamma_multiply(0.45)
        }
    };
    let boxed = snapped(ui, rect);
    painter.rect_filled(boxed, CornerRadius::same(4), fade(palette.bg_sunken));
    painter.rect_stroke(
        boxed,
        CornerRadius::same(4),
        Stroke::new(EDGE, fade(palette.line_strong)),
        StrokeKind::Inside,
    );
    let line = line_height(size::TEXT);
    let text = Text::new(
        painter,
        &name,
        Face::Body,
        size::TEXT,
        0.0,
        fade(palette.ink),
    );
    text.paint_in_line(
        painter,
        pos2(
            rect.min.x + EDGE + PAD_X + INSET,
            rect.center().y - line / 2.0,
        ),
        line,
    );
    chevron(
        painter,
        pos2(rect.max.x - 10.0, rect.center().y),
        fade(palette.ink),
    );

    if held(connected, can_operate) {
        let glyph = explain::glyph(size::TEXT);
        explain::show(
            ui,
            id.with("why"),
            pos2(rect.max.x + MARK_GAP, rect.center().y - glyph / 2.0),
            size::TEXT,
            &explain::Says::about(
                &*state.speech,
                state.speech.needs_operate_profile(),
                state.speech.active_profile(),
            ),
            palette,
            &mut state.focus,
        );
    }

    if kept.open {
        list(ui, id, rect, kept, profiles, shown, active, palette, state);
    }
}

/// The chevron of a combo box, pointing down, its middle at `at`.
fn chevron(painter: &Painter, at: Pos2, colour: egui::Color32) {
    painter.add(Shape::line(
        vec![
            pos2(at.x - 4.0, at.y - 2.0),
            pos2(at.x, at.y + 2.0),
            pos2(at.x + 4.0, at.y - 2.0),
        ],
        Stroke::new(1.5, colour),
    ));
}

/// The open list under the box, over everything, in a layer of its own:
/// one row per profile, the one shown marked, the one under the pointer lit.
#[expect(
    clippy::too_many_arguments,
    reason = "the box, the profiles and the frame's state"
)]
fn list(
    ui: &Ui,
    id: Id,
    under: Rect,
    kept: &mut Kept,
    profiles: &[Profile],
    shown: Option<&str>,
    active: Option<&str>,
    palette: &Palette,
    state: &mut State,
) {
    let line = line_height(size::TEXT);
    let row = line + 2.0 * look::SPACE[0];
    #[expect(clippy::cast_precision_loss, reason = "a few profiles")]
    let height = row * profiles.len() as f32 + 2.0 * EDGE;
    let rect = Rect::from_min_size(
        pos2(under.min.x, under.max.y + 1.0),
        vec2(under.width(), height),
    );
    let sheet = layer(ui, "profile list", Order::Foreground, rect);
    let painter = sheet.painter();
    painter.rect_filled(rect, CornerRadius::same(4), palette.bg_panel);
    painter.rect_stroke(
        rect,
        CornerRadius::same(4),
        Stroke::new(EDGE, palette.line_strong),
        StrokeKind::Inside,
    );
    let mut chosen = None;
    for (at, profile) in profiles.iter().enumerate() {
        #[expect(clippy::cast_precision_loss, reason = "a few profiles")]
        let top = rect.min.y + EDGE + row * at as f32;
        let place = Rect::from_min_size(
            pos2(rect.min.x + EDGE, top),
            vec2(rect.width() - 2.0 * EDGE, row),
        );
        let response = sheet.interact(place, id.with(("profile", at)), Sense::click());
        Told::new(egui::Role::ListBoxOption)
            .named(&profile.name)
            .selected(Some(profile.id.as_str()) == shown)
            .on(&sheet, &response);

        if response.hovered() || Some(profile.id.as_str()) == shown {
            painter.rect_filled(place, CornerRadius::ZERO, palette.bg_row_hot);
        }
        Text::new(
            painter,
            &profile.name,
            Face::Body,
            size::TEXT,
            0.0,
            palette.ink,
        )
        .paint_in_line(
            painter,
            pos2(place.min.x + PAD_X, top + look::SPACE[0]),
            line,
        );
        if response.clicked() {
            chosen = Some(profile.clone());
        }
    }
    let (escape, pressed_beside) = ui.input(|input| {
        (
            input.key_pressed(Key::Escape),
            input.pointer.any_pressed()
                && input
                    .pointer
                    .interact_pos()
                    .is_some_and(|at| !rect.contains(at) && !under.contains(at)),
        )
    });
    if let Some(profile) = chosen {
        kept.open = false;
        activate(kept, &profile, active, &mut state.requests);
    } else if escape || pressed_beside {
        kept.open = false;
    }
}

#[cfg(test)]
mod tests {
    //! The switch: what it asks,
    //! what it says afterwards, and what it turns away.

    use hwcockpit_config::Mode;
    use serde_json::json;

    use super::*;
    use crate::bridge::{Failure, FailureCode};
    use crate::words::Speech;
    use crate::words::locale::Locale;

    fn speech() -> Speech {
        Speech::new(Locale::restore(Some("de"), None, "de-DE"))
    }

    fn profile(id: &str, name: &str, regulated: bool) -> Profile {
        let mut assignments = std::collections::BTreeMap::new();
        assignments.insert(
            "lpc/nct6779d/control/0".to_owned(),
            if regulated {
                Mode::Curve {
                    curve: "cpu".to_owned(),
                }
            } else {
                Mode::Auto
            },
        );
        Profile {
            id: id.to_owned(),
            name: name.to_owned(),
            assignments,
        }
    }

    /// A switch answered and the configuration read after it, the read
    /// failing: the receipt names the profile as the switch had it.
    fn switched(
        kept: &mut Kept,
        requests: &mut Requests,
        toasts: &mut Toasts,
        now: f64,
        speech: &dyn Words,
    ) {
        answered(kept, &Ok(json!({})), requests, toasts, now, speech);
        let asked = requests.take();
        if asked.iter().any(|each| each.reply == Reply::ActivatedRead) {
            read(
                kept,
                &Err(Failure::of(FailureCode::Timeout)),
                toasts,
                now,
                speech,
            );
        }
    }

    #[test]
    fn it_asks_the_service_and_says_which_profile_is_in_force_now() {
        let speech = speech();
        let mut kept = Kept::default();
        let mut requests = Requests::default();
        ask(&mut kept, "leistung", "Leistung", false, &mut requests);
        let asked = requests.take();
        assert_eq!(asked.len(), 1);
        assert_eq!(asked[0].method, "profiles.activate");
        assert_eq!(asked[0].params, json!({ "profile": "leistung" }));
        assert_eq!(asked[0].reply, Reply::Activated);
        // The box shows the profile asked for until the answer.
        assert_eq!(
            kept.pending.as_ref().map(|(id, _, _)| id.as_str()),
            Some("leistung")
        );
        let mut toasts = Toasts::default();
        answered(
            &mut kept,
            &Ok(json!({ "profile": "leistung", "revision": 24 })),
            &mut requests,
            &mut toasts,
            1.0,
            &*speech,
        );
        // It reads what is stored before it says so: the switch stays on its
        // way, and nothing is said yet.
        let reading = requests.take();
        assert_eq!(reading.len(), 1);
        assert_eq!(reading[0].method, "config.get");
        assert_eq!(reading[0].reply, Reply::ActivatedRead);
        assert!(kept.pending.is_some());
        assert_eq!(toasts.receipts().count(), 0);
        // "names the profile as it is stored, not as the caller had it".
        let config = hwcockpit_config::Config {
            profiles: vec![profile("leistung", "Volle Leistung", true)],
            active_profile: Some("leistung".to_owned()),
            ..hwcockpit_config::Config::default()
        };
        read(
            &mut kept,
            &Ok(json!({ "revision": 24, "config": config })),
            &mut toasts,
            1.0,
            &*speech,
        );
        assert_eq!(kept.pending, None);
        let receipt = toasts.receipts().next().expect("a receipt");
        assert_eq!(receipt.kind, ToastKind::Ok);
        assert_eq!(receipt.title, "Profil „Volle Leistung“ ist aktiv.");
        assert_eq!(receipt.hint.as_deref(), Some(speech.profile_switched_why()));
    }

    #[test]
    fn it_warns_where_the_profile_hands_every_fan_back_to_the_board() {
        let speech = speech();
        assert!(decides_nothing(&profile("bios", "BIOS", false)));
        assert!(!decides_nothing(&profile("leise", "Leise", true)));
        let mut kept = Kept::default();
        let mut requests = Requests::default();
        ask(&mut kept, "bios", "BIOS", true, &mut requests);
        let mut toasts = Toasts::default();
        switched(&mut kept, &mut requests, &mut toasts, 1.0, &*speech);
        let receipt = toasts.receipts().next().expect("a receipt");
        assert_eq!(receipt.kind, ToastKind::Warn);
        assert_eq!(
            receipt.hint.as_deref(),
            Some(speech.profile_regulates_nothing())
        );
    }

    /// "offers the way back on that warning, and goes back the way it came",
    /// "offers no way back where no profile was in force before" and "offers
    /// nothing on a plain receipt".
    #[test]
    fn the_warning_offers_the_way_back_to_the_profile_in_force_before() {
        let speech = speech();
        let config = hwcockpit_config::Config {
            profiles: vec![
                profile("leise", "Leise", true),
                profile("bios", "BIOS", false),
            ],
            active_profile: Some("leise".to_owned()),
            ..hwcockpit_config::Config::default()
        };
        let mut kept = Kept {
            in_force: in_force(Some(&config)),
            ..Kept::default()
        };
        assert_eq!(
            kept.in_force,
            Some(("leise".to_owned(), "Leise".to_owned(), false))
        );
        let mut requests = Requests::default();
        ask(&mut kept, "bios", "BIOS", true, &mut requests);
        // What is in force changes before the answer comes; the way back is
        // the one read when the switch was asked for.
        kept.in_force = Some(("bios".to_owned(), "BIOS".to_owned(), true));
        let mut toasts = Toasts::default();
        switched(&mut kept, &mut requests, &mut toasts, 1.0, &*speech);
        let warned = toasts.receipts().next().expect("a warning").clone();
        let action = warned.action.expect("a way back");
        assert_eq!(action.label, speech.undo());
        assert_eq!(
            action.does,
            Does::Activate {
                id: "leise".to_owned(),
                name: "Leise".to_owned(),
                nothing: false,
            }
        );
        // Undoing is a switch like any other, with a receipt of its own.
        assert!(toasts.act(warned.id).is_some());
        let _ = requests.take();
        ask(&mut kept, "leise", "Leise", false, &mut requests);
        assert_eq!(requests.take()[0].params, json!({ "profile": "leise" }));
        switched(&mut kept, &mut requests, &mut toasts, 2.0, &*speech);
        let receipt = toasts.receipts().next().expect("a receipt");
        assert_eq!(receipt.kind, ToastKind::Ok);
        assert_eq!(receipt.action, None);

        // Where no profile was in force, there is nothing to go back to.
        let mut kept = Kept::default();
        let mut toasts = Toasts::default();
        ask(&mut kept, "bios", "BIOS", true, &mut requests);
        switched(&mut kept, &mut requests, &mut toasts, 1.0, &*speech);
        assert_eq!(toasts.receipts().next().expect("a warning").action, None);
    }

    /// It does nothing for the profile that is already in force: nothing
    /// asked, nothing on its way, nothing said.
    #[test]
    fn it_does_nothing_for_the_profile_that_is_already_in_force() {
        let mut kept = Kept::default();
        let mut requests = Requests::default();
        let quiet = profile("quiet", "Leise", true);
        activate(&mut kept, &quiet, Some("quiet"), &mut requests);
        assert_eq!(requests.take().len(), 0);
        assert_eq!(kept.pending, None);
        // Another profile is asked for as before.
        activate(&mut kept, &quiet, Some("loud"), &mut requests);
        assert_eq!(requests.take()[0].params, json!({ "profile": "quiet" }));
    }

    #[test]
    fn it_turns_away_a_second_switch_while_the_first_is_on_its_way() {
        let mut kept = Kept::default();
        let mut requests = Requests::default();
        ask(&mut kept, "leistung", "Leistung", false, &mut requests);
        ask(&mut kept, "leise", "Leise", false, &mut requests);
        assert_eq!(requests.take().len(), 1);
        assert_eq!(
            kept.pending.as_ref().map(|(id, _, _)| id.as_str()),
            Some("leistung")
        );
    }

    #[test]
    fn a_refusal_is_said_with_its_reason_as_a_failure_that_stays_and_the_switch_is_usable_again() {
        let speech = speech();
        let mut kept = Kept::default();
        let mut requests = Requests::default();
        ask(&mut kept, "leistung", "Leistung", false, &mut requests);
        let mut toasts = Toasts::default();
        answered(
            &mut kept,
            &Err(Failure::of(FailureCode::NotFound)),
            &mut requests,
            &mut toasts,
            1.0,
            &*speech,
        );
        assert_eq!(requests.take().len(), 1, "the switch, and no read after it");
        let failure = toasts.failures().next().expect("a failure");
        assert_eq!(failure.title, speech.profile_not_switched());
        assert_eq!(
            failure.hint.as_deref(),
            Some(speech.profile_refusal("not_found").as_str())
        );
        assert_eq!(kept.pending, None);
        // An answer to nothing asked says nothing.
        switched(&mut kept, &mut requests, &mut toasts, 2.0, &*speech);
        assert_eq!(toasts.receipts().count(), 0);
        ask(&mut kept, "leistung", "Leistung", false, &mut requests);
        assert_eq!(requests.take().len(), 1, "usable again");
    }

    #[test]
    fn it_is_locked_without_the_right_and_says_why_only_where_the_right_is_missing() {
        let profiles = [profile("leise", "Leise", true)];
        assert!(usable(&profiles, true));
        assert!(!usable(&profiles, false));
        assert!(!usable(&[], true));
        assert!(held(true, false));
        // Without a service the sentence about the right would be untrue.
        assert!(!held(false, false));
        assert!(!held(true, true));
    }

    /// "does nothing for the profile that is already in force": nothing
    /// asked, and the box left as it stands.
    #[test]
    fn does_nothing_for_the_profile_that_is_already_in_force() {
        let mut kept = Kept::default();
        let mut requests = Requests::default();
        activate(
            &mut kept,
            &profile("leise", "Leise", true),
            Some("leise"),
            &mut requests,
        );
        assert_eq!(requests.take(), []);
        assert_eq!(kept.pending, None);
        // Another one is asked for.
        activate(
            &mut kept,
            &profile("leistung", "Leistung", true),
            Some("leise"),
            &mut requests,
        );
        assert_eq!(requests.take().len(), 1);
    }
}
