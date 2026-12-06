// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The card "Freigegebene Konten" of the settings page: the accounts and
//! groups that may operate besides the administrators (ADR-0006,
//! `security.operators`), its arithmetic in `accounts.rs`.
//!
//! **What it shows**: what the list does and when a change takes hold -
//! said always, because a window already open does not change its rights;
//! the list by name, Windows asked for the names whenever the list changes
//! (`account_names`, an errand through `control::Control`); a SID Windows
//! has no name for stands as itself with the reason beside it, and until the
//! names have come, or where asking failed, the SIDs stand alone. A group
//! that holds everybody is not warned about but says so.
//!
//! **Changing it**: a name is typed and resolved by Windows (`account_sid`);
//! a name Windows does not know is said under the field, and so is a SID
//! listed already - otherwise it is stored at once, as is a removal, through
//! the page's one way of storing (`Settings::write`). It takes
//! the right "Verwalten": without it the list is shown and nothing on it can
//! be pressed, and the card says why - as without the service and before
//! the configuration has been read (`locked`).
//!
//! **The field** is a plain text field, in the system's own look, taking its
//! share of the row: an edge of 1 px with a corner
//! of 2 on the field's colour, the system's type at 13.33 px, 21 px high in
//! the middle of the row's 24.
//!
//! To a screen reader (`shell/access.rs`) what came of a name is said as it
//! arrives. **Not built yet**: the list's name and the buttons' names with
//! the account.

use std::collections::BTreeMap;

use egui::{CornerRadius, Id, Rect, Stroke, StrokeKind, TextEdit, Ui, pos2, vec2};
use serde_json::Value;

use super::accounts::{approves_everybody, same_sid};
use crate::bridge::Failure;
use crate::components::minor::Minor;
use crate::components::settings_row::{self, Hint, Shape, Words as RowWords};
use crate::look::{self, Palette, SPACE, size};
use crate::requests::{Answer, Errand, Reply, Requests};
use crate::shell::focus::{Focus, Ring};
use crate::shell::text::{Face, line_height, wrapped};
use crate::shell::toasts::{ToastKind, Toasts};
use crate::shell::{State, snapped};
use crate::words::Words;
use crate::words::locale::Locale;

/// A change of the list, on its way to the configuration.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Change {
    /// One more SID approved, typed as this name.
    Approve { sid: String, name: String },
    /// One SID taken off, shown under this name.
    Withdraw { sid: String, name: String },
}

/// What the card keeps from frame to frame.
#[derive(Debug, Default)]
pub(super) struct Operators {
    /// The names Windows gave, by SID: a name, none where Windows knows
    /// none, and no entry for a SID not asked about yet (`names`).
    names: BTreeMap<String, Option<String>>,
    /// The list last asked about, and the number of that question: an
    /// answer about an older list is dropped.
    asked: Vec<String>,
    names_ask: u64,
    /// What was typed into the field and not approved yet (`typed`).
    pub(super) typed: String,
    /// Whether Windows is being asked for a typed name's SID (`looking`),
    /// the number of that question, and the name it is about.
    looking: bool,
    sid_ask: u64,
    looked_for: String,
    /// The SID Windows answered, waiting for the next frame to be held
    /// against the list.
    resolved: Option<String>,
    /// Whether a change is on its way to the service (`busy`).
    busy: bool,
    /// What came of the name last typed, under the field (`said`).
    said: Option<String>,
    /// Whether the field takes the keyboard on the next frame: the button
    /// it was on went with the entry.
    to_field: bool,
}

/// Why nothing on the card can be changed right now (`locked`), in the
/// order the reasons matter.
pub(super) fn locked(
    connected: bool,
    read: bool,
    can_manage: bool,
    words: &dyn Words,
) -> Option<&str> {
    if !connected {
        Some(words.setting_needs_service())
    } else if !read {
        Some(words.setting_not_read())
    } else if !can_manage {
        Some(words.needs_manage_operators())
    } else {
        None
    }
}

impl Operators {
    /// Whether something is on its way.
    pub(super) fn busy(&self) -> bool {
        self.busy || self.looking
    }

    /// What an entry is called on screen: its name, or the SID where none
    /// is known.
    fn name_of(&self, sid: &str) -> String {
        self.names
            .get(sid)
            .cloned()
            .flatten()
            .unwrap_or_else(|| sid.to_owned())
    }

    /// What the card does on every frame before it is drawn: Windows asked
    /// for the names whenever the list changed, and a SID it answered held
    /// against the list. Says the change to store, where there is one.
    pub(super) fn follow(
        &mut self,
        entries: &[String],
        requests: &mut Requests,
        words: &dyn Words,
    ) -> Option<Change> {
        if entries != self.asked.as_slice() {
            self.asked = entries.to_vec();
            if !entries.is_empty() {
                self.names_ask += 1;
                requests.run(
                    Errand::AccountNames(entries.to_vec()),
                    Reply::AccountNames(self.names_ask),
                );
            }
        }
        let sid = self.resolved.take()?;
        if let Some(listed) = entries.iter().find(|each| same_sid(each, &sid)) {
            self.said = Some(words.operator_already(&self.name_of(listed)));
            return None;
        }
        self.busy = true;
        Some(Change::Approve {
            sid,
            name: self.looked_for.clone(),
        })
    }

    /// Resolves the typed name (`approve`): read once, before the wait.
    pub(super) fn approve(&mut self, locked: bool, requests: &mut Requests) {
        let name = self.typed.trim().to_owned();
        if name.is_empty() || locked || self.looking || self.busy {
            return;
        }
        self.said = None;
        self.looking = true;
        self.sid_ask += 1;
        self.looked_for.clone_from(&name);
        requests.run(Errand::AccountSid(name), Reply::AccountSid(self.sid_ask));
    }

    /// Takes one entry off the list (`withdraw`).
    pub(super) fn withdraw(&mut self, sid: &str, locked: bool) -> Option<Change> {
        if locked || self.busy {
            return None;
        }
        self.busy = true;
        Some(Change::Withdraw {
            sid: sid.to_owned(),
            name: self.name_of(sid),
        })
    }

    /// Takes what Windows answered.
    pub(super) fn answered(&mut self, reply: Reply, answer: &Answer, words: &dyn Words) {
        match reply {
            Reply::AccountNames(number) if number == self.names_ask => {
                // A failure leaves the SIDs standing alone.
                if let Ok(Value::Array(found)) = answer {
                    for (sid, name) in self.asked.iter().zip(found) {
                        self.names
                            .insert(sid.clone(), name.as_str().map(str::to_owned));
                    }
                }
            }
            Reply::AccountSid(number) if number == self.sid_ask => {
                self.looking = false;
                match answer {
                    Err(_) => self.said = Some(words.operator_lookup_failed().to_owned()),
                    Ok(Value::String(sid)) => self.resolved = Some(sid.clone()),
                    Ok(_) => self.said = Some(words.operator_not_found(&self.looked_for)),
                }
            }
            _ => {}
        }
    }

    /// A change stored: said, with when it takes hold (`store`).
    pub(super) fn stored(
        &mut self,
        change: &Change,
        toasts: &mut Toasts,
        now: f64,
        words: &dyn Words,
    ) {
        self.busy = false;
        match change {
            Change::Approve { name, .. } => {
                toasts.show(
                    ToastKind::Ok,
                    &words.operator_added(name),
                    Some(words.operators_when()),
                    now,
                );
                self.typed.clear();
            }
            Change::Withdraw { name, .. } => {
                toasts.show(
                    ToastKind::Ok,
                    &words.operator_removed(name),
                    Some(words.operators_when()),
                    now,
                );
                self.to_field = true;
            }
        }
    }

    /// A change refused: a finding of the service about the list in the
    /// finding's own words, everything else in the words every save of this
    /// card has; what was typed stays.
    pub(super) fn failed(
        &mut self,
        failure: &Failure,
        toasts: &mut Toasts,
        now: f64,
        words: &dyn Words,
        locale: &Locale,
    ) {
        self.busy = false;
        let finding = crate::curves::editor::issues_of(failure)
            .into_iter()
            .find(|issue| issue.path.starts_with("security"));
        let hint = finding.map_or_else(
            || words.operators_refusal(&failure.code.to_string()),
            |issue| crate::words::issues::issue_said(&issue, locale),
        );
        toasts.show(
            ToastKind::Crit,
            words.operators_not_changed(),
            Some(&hint),
            now,
        );
    }
}

/// The field's height, and its type (measured on 2026-10-31: 21 px in a row
/// of 24).
const FIELD_HEIGHT: f32 = 21.0;
const FIELD_TYPE: f32 = 13.333;

/// A plain text field: an edge of `#858585` on `#3b3b3b` in the dark theme,
/// `#767676` on white in the light one, a corner of 2, padded 1 px above and
/// below and 2 px beside, the field's ink. Says whether Enter was pressed in
/// it.
fn plain_field(
    ui: &Ui,
    id: Id,
    rect: Rect,
    text: &mut String,
    held: bool,
    palette: &Palette,
    focus: &mut Focus,
) -> bool {
    // In the theme's controls (`look::Controls`).
    let (ground, edge, ink) = (
        palette.controls.field,
        palette.controls.edge,
        palette.controls.field_ink,
    );
    let painter = ui.painter();
    let boxed = snapped(ui, rect);
    painter.rect_filled(boxed, CornerRadius::same(2), ground);
    painter.rect_stroke(
        boxed,
        CornerRadius::same(2),
        Stroke::new(1.0, edge),
        StrokeKind::Inside,
    );
    let line = line_height(FIELD_TYPE);
    let inner = Rect::from_min_max(
        pos2(rect.min.x + 3.0, rect.center().y - line / 2.0),
        pos2(rect.max.x - 3.0, rect.center().y + line / 2.0),
    );
    let mut child = crate::shell::child(ui, inner, rect.intersect(ui.clip_rect()));
    let response = child.add(
        TextEdit::singleline(text)
            .id(id)
            .font(look::body(FIELD_TYPE))
            .text_color(ink)
            .frame(egui::Frame::NONE)
            .margin(egui::Margin::ZERO)
            .interactive(!held)
            .desired_width(inner.width()),
    );
    focus.stop(ui, &response, Ring::around(rect, 2.0));
    crate::shell::access::field(&child, &response);
    (response.has_focus() || response.lost_focus())
        && ui.input(|input| input.key_pressed(egui::Key::Enter))
}

/// Draws the card's body from `top` - under its head -, `width` wide; says
/// where it ends, and the change a press asked for.
#[expect(
    clippy::too_many_arguments,
    clippy::too_many_lines,
    reason = "the card's parts in the document's order, and the frame's state"
)]
pub(super) fn body(
    ui: &Ui,
    id: Id,
    left: f32,
    top: f32,
    width: f32,
    card: &mut Operators,
    operators: Option<&[String]>,
    withheld: bool,
    locked: Option<&str>,
    palette: &Palette,
    state: &mut State,
) -> (f32, Option<Change>) {
    let speech = state.speech;
    let words: &dyn Words = &*speech;
    let inner_left = left + SPACE[6];
    let inner = width - 2.0 * SPACE[6];
    // Each SID once: what is stored names none twice.
    let mut entries: Vec<String> = Vec::new();
    for sid in operators.unwrap_or_default() {
        if !entries.contains(sid) {
            entries.push(sid.clone());
        }
    }
    let mut change = card.follow(&entries, &mut state.requests, words);
    let mut y = settings_row::paint_sentences(
        ui,
        &[
            Hint::of(words.operators_what()),
            Hint::of(words.operators_when()),
        ],
        inner_left,
        top + SPACE[5],
        inner,
        palette,
    ) + SPACE[5];

    if operators.is_some() {
        if entries.is_empty() {
            // Left out by the service for a window that may only read
            // (ADR-0225): not "none", but not this window's to see.
            let said = if withheld {
                words.operators_withheld()
            } else {
                words.operators_none()
            };
            y = settings_row::paint_sentences(
                ui,
                &[Hint::of(said)],
                inner_left,
                y + SPACE[5],
                inner,
                palette,
            ) + SPACE[5];
        } else {
            // One entry a line: its name, under it its SID and what is to
            // be said of it; the button at the right edge.
            let painter = ui.painter();
            for (index, sid) in entries.iter().enumerate() {
                painter.rect_filled(
                    snapped(ui, Rect::from_min_size(pos2(left, y), vec2(width, 1.0))),
                    0.0,
                    palette.line_soft,
                );
                let entry_top = y + 1.0 + SPACE[3];
                let name = card.names.get(sid).cloned();
                let label = name.clone().flatten().unwrap_or_else(|| sid.clone());
                // Named for a screen reader by whom it takes off.
                let remove = Minor::new(painter, words.operator_remove(), palette)
                    .named(&words.operator_remove_named(&label))
                    .held(card.busy, false);
                let who_width = if locked.is_none() {
                    inner - SPACE[5] - remove.width()
                } else {
                    inner
                };
                let mut at = entry_top;
                for text in wrapped(
                    painter,
                    &label,
                    Face::Body,
                    size::BODY,
                    palette.ink,
                    who_width,
                    0.0,
                ) {
                    text.paint_in_line(painter, pos2(inner_left, at), line_height(size::BODY));
                    at += line_height(size::BODY);
                }
                if matches!(name, Some(Some(_))) {
                    at += SPACE[0];
                    for text in wrapped(
                        painter,
                        sid,
                        Face::Mono,
                        size::SMALL,
                        palette.ink_faint,
                        who_width,
                        0.0,
                    ) {
                        text.paint_in_line(painter, pos2(inner_left, at), line_height(size::SMALL));
                        at += line_height(size::SMALL);
                    }
                }
                let mut hints = Vec::new();
                if name == Some(None) {
                    hints.push(Hint::of(words.operator_unknown()));
                }
                if approves_everybody(sid) {
                    hints.push(Hint::of(words.operator_everyone()));
                }
                for hint in hints {
                    at = settings_row::paint_sentences(
                        ui,
                        &[hint],
                        inner_left,
                        at + SPACE[0],
                        who_width,
                        palette,
                    );
                }
                let mut bottom = at;
                if locked.is_none() {
                    let at_button = pos2(inner_left + inner - remove.width(), entry_top);
                    if remove.show(
                        ui,
                        id.with(("remove", index)),
                        at_button,
                        true,
                        palette,
                        state,
                    ) {
                        change = change.or_else(|| card.withdraw(sid, locked.is_some()));
                    }
                    bottom = bottom.max(entry_top + Minor::height());
                }
                y = bottom + SPACE[3];
            }
        }
    }

    if let Some(locked) = locked {
        // Why nothing can be changed, parted from the list as a row is.
        ui.painter().rect_filled(
            snapped(ui, Rect::from_min_size(pos2(left, y), vec2(width, 1.0))),
            0.0,
            palette.line_soft,
        );
        y = settings_row::paint_sentences(
            ui,
            &[Hint::of(locked)],
            inner_left,
            y + 1.0 + SPACE[5],
            inner,
            palette,
        ) + SPACE[5];
        return (y, change);
    }

    // The field and its button, a form: Enter approves as the button does.
    let about = [Hint::of(words.operator_field_hint())];
    let below: Vec<Hint<'_>> = card
        .said
        .as_deref()
        .map(|said| Hint::finding(said, false))
        .into_iter()
        .collect();
    // The first row of its form: no row stands over it.
    let row = settings_row::lay_shaped(
        ui,
        left,
        y,
        width,
        true,
        &RowWords {
            label: words.operator_field(),
            tag: None,
            about: &about,
            below: None,
            more: 0.0,
        },
        &below,
        Shape::Full,
        Minor::height(),
        palette,
    );
    settings_row::paint(ui, &row, palette);
    // What came of the name typed, a status region, said as it
    // arrives; the sentence under the field stays as it is drawn.
    if let Some(said) = card.said.as_deref() {
        crate::shell::access::region(
            ui,
            id.with("field said"),
            Rect::from_min_size(pos2(row.control.min.x, row.control.max.y), vec2(1.0, 1.0)),
            crate::shell::access::Tone::Status,
            said,
        );
    }
    let held = card.looking || card.busy;
    let button = Minor::new(
        ui.painter(),
        if card.looking {
            words.operator_looking()
        } else if card.busy {
            words.saving()
        } else {
            words.operator_add()
        },
        palette,
    )
    .held(card.typed.trim().is_empty() || held, held);
    let field = Rect::from_min_size(
        pos2(
            row.control.min.x,
            row.control.center().y - FIELD_HEIGHT / 2.0,
        ),
        vec2(
            (row.control.width() - SPACE[2] - button.width()).max(0.0),
            FIELD_HEIGHT,
        ),
    );
    let field_id = id.with("field");
    if card.to_field {
        card.to_field = false;
        state.focus.give(ui, field_id);
    }
    let before = card.typed.clone();
    let entered = plain_field(
        ui,
        field_id,
        field,
        &mut card.typed,
        held,
        palette,
        &mut state.focus,
    );
    // What was said about the last name goes once the field is changed.
    if card.typed != before {
        card.said = None;
    }
    let pressed = button.show(
        ui,
        id.with("approve"),
        pos2(field.max.x + SPACE[2], row.control.min.y),
        true,
        palette,
        state,
    );
    if pressed || entered {
        card.approve(false, &mut state.requests);
    }
    (y + row.height, change)
}

#[cfg(test)]
mod tests {
    //! The card's logic.

    use serde_json::json;

    use super::*;
    use crate::bridge::FailureCode;
    use crate::words::Speech;

    const OPERATOR: &str = "S-1-5-21-1000-2000-3000-1001";

    #[test]
    fn the_names_are_asked_whenever_the_list_changes_and_an_old_answer_is_dropped() {
        let words = Speech::default();
        let mut card = Operators::default();
        let mut requests = Requests::default();
        let list = vec![OPERATOR.to_owned(), "S-1-5-32-545".to_owned()];
        assert_eq!(card.follow(&list, &mut requests, &*words), None);
        assert_eq!(card.follow(&list, &mut requests, &*words), None);
        let asked = requests.take_errands();
        assert_eq!(
            asked,
            [(Errand::AccountNames(list.clone()), Reply::AccountNames(1))]
        );
        card.answered(
            Reply::AccountNames(1),
            &Ok(json!([r"PC\Bediener", null])),
            &*words,
        );
        assert_eq!(card.name_of(OPERATOR), r"PC\Bediener");
        assert_eq!(card.names.get("S-1-5-32-545"), Some(&None));
        assert_eq!(card.name_of("S-1-5-32-545"), "S-1-5-32-545");
        // A shorter list asks again; an answer to the older question lands
        // nowhere.
        let _ = card.follow(&list[..1], &mut requests, &*words);
        card.answered(Reply::AccountNames(1), &Ok(json!(["anders"])), &*words);
        assert_eq!(card.name_of(OPERATOR), r"PC\Bediener");
        // Nothing asked for an empty list.
        let _ = requests.take_errands();
        let _ = card.follow(&[], &mut requests, &*words);
        assert_eq!(requests.take_errands(), []);
    }

    #[test]
    fn a_typed_name_is_resolved_and_stored_or_said_under_the_field() {
        let words = Speech::default();
        let mut card = Operators::default();
        let mut requests = Requests::default();
        let list = vec![OPERATOR.to_owned()];
        let _ = card.follow(&list, &mut requests, &*words);
        let _ = requests.take_errands();
        // Unknown to Windows: said, nothing stored.
        card.typed = "niemand".to_owned();
        card.approve(false, &mut requests);
        assert_eq!(
            requests.take_errands(),
            [(
                Errand::AccountSid("niemand".to_owned()),
                Reply::AccountSid(1)
            )]
        );
        card.answered(Reply::AccountSid(1), &Ok(json!(null)), &*words);
        assert_eq!(
            card.said.as_deref(),
            Some("Windows kennt kein Konto und keine Gruppe namens „niemand“.")
        );
        // Listed already: said by the name the list shows.
        card.names
            .insert(OPERATOR.to_owned(), Some(r"PC\Bediener".to_owned()));
        card.typed = r"pc\bediener".to_owned();
        card.approve(false, &mut requests);
        card.answered(Reply::AccountSid(2), &Ok(json!(OPERATOR)), &*words);
        assert_eq!(card.follow(&list, &mut requests, &*words), None);
        assert_eq!(
            card.said.as_deref(),
            Some(r"„PC\Bediener“ ist schon freigegeben.")
        );
        // Windows could not be asked.
        card.approve(false, &mut requests);
        card.answered(
            Reply::AccountSid(3),
            &Err(Failure::of(FailureCode::InternalError)),
            &*words,
        );
        assert_eq!(card.said.as_deref(), Some(words.operator_lookup_failed()));
        // A new name: stored after the ones there, and the field emptied.
        card.typed = r" VORDEFINIERT\Benutzer ".to_owned();
        card.approve(false, &mut requests);
        card.answered(Reply::AccountSid(4), &Ok(json!("S-1-5-32-545")), &*words);
        let change = card.follow(&list, &mut requests, &*words);
        assert_eq!(
            change,
            Some(Change::Approve {
                sid: "S-1-5-32-545".to_owned(),
                name: r"VORDEFINIERT\Benutzer".to_owned(),
            })
        );
        let mut toasts = Toasts::default();
        card.stored(&change.expect("a change"), &mut toasts, 0.0, &*words);
        assert_eq!(card.typed, "");
        let said: Vec<_> = toasts.receipts().cloned().collect();
        assert_eq!(said[0].title, r"„VORDEFINIERT\Benutzer“ freigegeben.");
        assert_eq!(said[0].hint.as_deref(), Some(words.operators_when()));
    }

    #[test]
    fn a_refusal_keeps_what_was_typed_and_says_why() {
        let words = Speech::default();
        let mut card = Operators {
            typed: r"PC\Bediener".to_owned(),
            busy: true,
            ..Operators::default()
        };
        let mut toasts = Toasts::default();
        card.failed(
            &Failure::of(FailureCode::Unauthorized),
            &mut toasts,
            0.0,
            &*words,
            &Locale::GERMAN,
        );
        assert!(!card.busy);
        assert_eq!(card.typed, r"PC\Bediener");
        let said: Vec<_> = toasts.failures().cloned().collect();
        assert_eq!(said[0].title, "Freigegebene Konten nicht geändert.");
        assert_eq!(
            said[0].hint.as_deref(),
            Some(words.needs_manage_operators())
        );
        // Taken off: the change names the entry as the list shows it.
        card.names
            .insert(OPERATOR.to_owned(), Some(r"PC\Bediener".to_owned()));
        assert_eq!(
            card.withdraw(OPERATOR, false),
            Some(Change::Withdraw {
                sid: OPERATOR.to_owned(),
                name: r"PC\Bediener".to_owned(),
            })
        );
        // Nothing while a change is on its way, or locked.
        assert_eq!(card.withdraw(OPERATOR, false), None);
    }

    #[test]
    fn what_is_locked_is_said_in_the_order_it_matters() {
        let words = Speech::default();
        assert_eq!(
            locked(false, false, false, &*words),
            Some(words.setting_needs_service())
        );
        assert_eq!(
            locked(true, false, true, &*words),
            Some(words.setting_not_read())
        );
        assert_eq!(
            locked(true, true, false, &*words),
            Some(words.needs_manage_operators())
        );
        assert_eq!(locked(true, true, true, &*words), None);
    }
}
