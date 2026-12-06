// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! "Neues Profil" (ADR-0192), on the window's one dialog frame
//! (`crate::dialogs::shell`: a press beside it lets it go), 440 px wide.
//!
//! A name, and how the profile starts. **A copy is the choice set by
//! default**, the running profile chosen (A3) - or the profile it is opened
//! for, as "Kopieren als neues Profil …" in a tab's menu opens it, under
//! that heading; the empty profile, every output with the board, is offered
//! second and says what it does. A name taken is said at once under the
//! field, an empty one only after "Anlegen" was pressed. Enter in the field
//! is "Anlegen", as a form's submit.
//!
//! **Nothing is decided here**: the page hands in the profiles and how a
//! name is judged, and gets back the name and the profile
//! copied ([`Answer`]). Opened fresh each time ([`Making::new`]).
//!
//! **The keyboard**: the field takes it as the dialog opens (its first
//! stop); Tab goes on to the checked radio - the group is one stop -, the
//! choice of profile where a copy is chosen, and the
//! foot's buttons; an arrow on a radio checks the other.
//!
//! To a screen reader (`shell/access.rs`) the dialog is named by its heading,
//! its two ways radios, and a refused name an alert as it appears.

use egui::{CursorIcon, Id, Key, Rect, Sense, Ui, pos2, vec2};

use super::profile_tabs::ProfileOffer;
use crate::components::radio;
use crate::components::select::{self, Select};
use crate::components::text_field;
use crate::curves::profiles::{MAX_PROFILE_NAME, NameRefusal};
use crate::dialogs::shell::{self, Action, Spec};
use crate::look::{self, Palette, size};
use crate::shell::State;
use crate::shell::access::Told;
use crate::shell::focus::Ring;
use crate::shell::text::{Face, Text, line_height, wrapped};
use crate::words::Words;

/// How wide the dialogue stands.
const WIDTH: f32 = 440.0;

/// The form's gaps (8 px), the group's (6 px, and 6 px under its legend),
/// the gap in a choice (6 px), and the foot's room above it (4 px).
const FORM_GAP: f32 = look::SPACE[3];
const SET_GAP: f32 = look::SPACE[2];
const CHOICE_GAP: f32 = look::SPACE[2];
const FOOT_ABOVE: f32 = look::SPACE[1];

/// The field's height: a line at 12 px, 3 px of padding, its edge (25.39
/// as measured); a list of choices so padded (26).
fn field_height() -> f32 {
    line_height(size::TEXT) + 2.0 * (3.0 + 1.0)
}
const CHOICE_HEIGHT: f32 = 26.0;

/// A label holding a radio inline and a line of the body: the radio's top
/// margin raises the line to 21.3 px, its baseline the radio's foot, as
/// measured on 2026-11-02.
const INLINE_LABEL: f32 = 21.3;

/// What the dialogue keeps while it stands (`name`, `start`, `from`,
/// `tried`), and how it was opened.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Making {
    /// Its heading where it is not "Neues Profil": "Kopieren als neues
    /// Profil …".
    pub(crate) copying: bool,
    pub(crate) name: String,
    /// Whether the empty profile is chosen rather than a copy.
    pub(crate) empty: bool,
    /// The profile copied.
    pub(crate) from: String,
    /// Whether "Anlegen" was pressed once: an empty name is said only then.
    pub(crate) tried: bool,
}

impl Making {
    /// Opened fresh: an empty name, a copy of `from` - else of the running
    /// profile, else of the first.
    pub(crate) fn new(profiles: &[ProfileOffer], from: Option<&str>, copying: bool) -> Self {
        let from = profiles
            .iter()
            .find(|each| Some(each.id.as_str()) == from)
            .or_else(|| profiles.iter().find(|each| each.running))
            .or_else(|| profiles.first())
            .map_or_else(String::new, |each| each.id.clone());
        Self {
            copying,
            name: String::new(),
            empty: false,
            from,
            tried: false,
        }
    }

    /// What is said under the field (`said`): a clash at once, an empty
    /// name after a try.
    pub(crate) fn said(&self, refused: Option<NameRefusal>) -> Option<NameRefusal> {
        refused.filter(|refused| *refused != NameRefusal::Empty || self.tried)
    }

    /// "Anlegen" (`create`): tried, and the name and the profile copied -
    /// none for an empty one - where the name is not refused.
    pub(crate) fn create(&mut self, refused: Option<NameRefusal>) -> Option<Answer> {
        self.tried = true;
        if refused.is_some() {
            return None;
        }
        Some(Answer::Create {
            name: self.name.clone(),
            from: (!self.empty).then(|| self.from.clone()),
        })
    }
}

/// What the dialogue answers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Answer {
    Create { name: String, from: Option<String> },
    Close,
}

/// Draws the dialogue over the window; says what it answered.
#[expect(
    clippy::too_many_lines,
    reason = "the dialogue's parts in the document's order"
)]
pub(crate) fn show(
    ui: &Ui,
    making: &mut Making,
    profiles: &[ProfileOffer],
    refusal: &dyn Fn(&str) -> Option<NameRefusal>,
    palette: &Palette,
    state: &mut State,
) -> Option<Answer> {
    let id = Id::NULL.with("profile new");
    let speech = state.speech;
    let words: &dyn Words = &*speech;
    let dark = state.dark();
    let screen = ui.ctx().content_rect();
    let (_, inner) = shell::widths(screen, WIDTH);
    let measure = ui.painter().clone();
    let body_line = line_height(size::BODY);
    let small_line = line_height(size::SMALL);
    let note_line = line_height(size::NOTE);
    let refused = refusal(&making.name);
    let said = making.said(refused).map(|refused| {
        wrapped(
            &measure,
            words.profile_name_refused(refused.code()),
            Face::Body,
            size::NOTE,
            palette.bad,
            inner,
            0.0,
        )
    });
    #[expect(clippy::cast_precision_loss, reason = "a few lines")]
    let said_height = said
        .as_ref()
        .map_or(0.0, |said| FORM_GAP + note_line * said.len() as f32);
    let fieldset = small_line + SET_GAP + CHOICE_HEIGHT + SET_GAP + body_line;
    let content = line_height(size::HEAD)
        + shell::GAP
        + body_line
        + FORM_GAP
        + field_height()
        + said_height
        + FORM_GAP
        + fieldset
        + FORM_GAP
        + FOOT_ABOVE
        + shell::action_height();
    let dialog = shell::open(
        ui,
        id,
        Spec {
            width: WIDTH,
            alert: false,
            fractional: false,
        },
        content,
        palette,
        &mut state.focus,
    );
    let left = dialog.inner.min.x;
    let heading = if making.copying {
        words.profile_copy_as_new()
    } else {
        words.new_profile()
    };
    let mut y = dialog.heading(heading, palette);
    let mut answer = None;

    // "Name", in the capitals a field is headed in, on the line of the
    // label that holds it.
    let caps = |text: &str| {
        Text::new(
            &dialog.painter,
            &text.to_uppercase(),
            Face::Semibold,
            size::SMALL,
            0.08 * size::SMALL,
            palette.ink_faint,
        )
    };
    let label = caps(words.name_label());
    let strut = crate::shell::text::baseline_in(Face::Body, size::BODY, body_line);
    label.paint_on_baseline(&dialog.painter, left, y + strut);
    y += body_line + FORM_GAP;

    // The field: the dialog's first stop, which takes the keyboard as it
    // opens; ringed whenever it has it.
    let field = Rect::from_min_size(pos2(left, y), vec2(inner, field_height()));
    let field_id = id.with("name");
    let typed = text_field::show(
        &dialog.sheet,
        field_id,
        field,
        &mut making.name,
        MAX_PROFILE_NAME * 4,
        None,
        palette,
        &mut state.focus,
    );
    state
        .focus
        .ring_focused(&dialog.sheet, field_id, Ring::around(field, 4.0));
    let submitted = typed.entered;
    y += field_height();
    if let Some(said) = &said {
        y += FORM_GAP;
        // An alert: why the name is refused.
        #[expect(clippy::cast_precision_loss, reason = "a few lines")]
        crate::shell::access::live(
            &dialog.sheet,
            Rect::from_min_size(
                pos2(left, y),
                vec2(dialog.inner.width(), note_line * said.len() as f32),
            ),
            crate::shell::access::Tone::Alert,
        );
        for text in said {
            text.paint_in_line(&dialog.painter, pos2(left, y), note_line);
            y += note_line;
        }
    }
    y += FORM_GAP;

    // "Beginnt als": a copy of a profile, or empty.
    caps(words.profile_starts_as()).paint_in_line(&dialog.painter, pos2(left, y), small_line);
    y += small_line + SET_GAP;
    let space = Text::new(&measure, " ", Face::Body, size::BODY, 0.0, palette.ink).width();
    let copy_words = Text::new(
        &dialog.painter,
        words.profile_copy_of(),
        Face::Body,
        size::BODY,
        0.0,
        palette.ink,
    );
    // The first choice: its label - the radio inline, its baseline the
    // radio's foot - in the middle of the choice's row beside the select;
    // the second, the radio and its words as two parts in the middle of
    // a line of the body, under it.
    let copy_label = Rect::from_min_size(
        pos2(left, y + (CHOICE_HEIGHT - INLINE_LABEL) / 2.0),
        vec2(
            radio::MARGIN_LEFT + radio::SIZE + radio::MARGIN_RIGHT + space + copy_words.width(),
            INLINE_LABEL,
        ),
    );
    let copy_radio = Rect::from_min_size(
        pos2(
            copy_label.min.x + radio::MARGIN_LEFT,
            copy_label.min.y + radio::MARGIN_TOP,
        ),
        vec2(radio::SIZE, radio::SIZE),
    );
    let empty_words = Text::new(
        &dialog.painter,
        words.profile_empty(),
        Face::Body,
        size::BODY,
        0.0,
        palette.ink,
    );
    let empty_top = y + CHOICE_HEIGHT + SET_GAP;
    let empty_label = Rect::from_min_size(
        pos2(left, empty_top),
        vec2(
            radio::MARGIN_LEFT
                + radio::SIZE
                + radio::MARGIN_RIGHT
                + CHOICE_GAP
                + empty_words.width(),
            body_line,
        ),
    );
    let empty_radio = Rect::from_min_size(
        pos2(
            left + radio::MARGIN_LEFT,
            empty_top + (body_line - radio::MARGIN_TOP - radio::SIZE) / 2.0 + radio::MARGIN_TOP,
        ),
        vec2(radio::SIZE, radio::SIZE),
    );
    let copy_response = dialog
        .sheet
        .interact(copy_label, id.with("copy"), Sense::click())
        .on_hover_cursor(CursorIcon::Default);
    let empty_response = dialog
        .sheet
        .interact(empty_label, id.with("empty"), Sense::click())
        .on_hover_cursor(CursorIcon::Default);
    // A radio group of two, each named by its words.
    Told::new(egui::Role::RadioButton)
        .named(copy_words.text())
        .checked(!making.empty)
        .on(&dialog.sheet, &copy_response);
    Told::new(egui::Role::RadioButton)
        .named(empty_words.text())
        .checked(making.empty)
        .on(&dialog.sheet, &empty_response);

    // A press on a choice checks it; an arrow on the checked radio checks
    // the other and takes the keyboard there, as a radio group does. Done
    // before the group's stop is said, so that the radio checked now is the
    // one stop of the group in this frame's order.
    let arrow = ui.input(|input| {
        [
            Key::ArrowDown,
            Key::ArrowUp,
            Key::ArrowLeft,
            Key::ArrowRight,
        ]
        .iter()
        .any(|key| input.key_pressed(*key))
    });
    if empty_response.has_focus() && arrow {
        making.empty = false;
        state.focus.give(&dialog.sheet, copy_response.id);
    } else if copy_response.has_focus() && arrow {
        making.empty = true;
        state.focus.give(&dialog.sheet, empty_response.id);
    } else if copy_response.clicked() {
        making.empty = false;
        state.focus.hand(&dialog.sheet, copy_response.id);
    } else if empty_response.clicked() {
        making.empty = true;
        state.focus.hand(&dialog.sheet, empty_response.id);
    }

    radio::paint(&dialog.sheet, copy_radio, !making.empty, palette, dark);
    copy_words.paint_on_baseline(
        &dialog.painter,
        copy_radio.max.x + radio::MARGIN_RIGHT + space,
        copy_radio.max.y,
    );
    if !making.empty {
        state.focus.trap_stop(
            &dialog.sheet,
            &copy_response,
            Ring::around(copy_radio, radio::SIZE / 2.0),
        );
    }
    // The profile copied, switched off while the empty one is chosen.
    let names: Vec<String> = profiles
        .iter()
        .map(|each| words.profile_offered(&each.name, each.running))
        .collect();
    let chosen = profiles
        .iter()
        .position(|each| each.id == making.from)
        .unwrap_or(0);
    let choice_width = select::width(&measure, &names, inner - copy_label.width() - CHOICE_GAP);
    let choice = Rect::from_min_size(
        pos2(copy_label.max.x + CHOICE_GAP, y),
        vec2(choice_width, CHOICE_HEIGHT),
    );
    if let Some(picked) = select::show_kept_quiet(
        &dialog.sheet,
        id.with("from"),
        choice,
        &Select {
            names: &names,
            chosen,
            enabled: !making.empty,
            groups: &[],
        },
        palette,
        &mut state.focus,
        select::Look {
            font: size::TEXT,
            behind: Some(palette.bg_panel),
        },
    ) && let Some(profile) = profiles.get(picked)
    {
        making.from.clone_from(&profile.id);
    }
    radio::paint(&dialog.sheet, empty_radio, making.empty, palette, dark);
    empty_words.paint_in_line(
        &dialog.painter,
        pos2(
            empty_radio.max.x + radio::MARGIN_RIGHT + CHOICE_GAP,
            empty_top,
        ),
        body_line,
    );
    if making.empty {
        state.focus.trap_stop(
            &dialog.sheet,
            &empty_response,
            Ring::around(empty_radio, radio::SIZE / 2.0),
        );
    }
    y = empty_top + body_line + FORM_GAP + FOOT_ABOVE;

    // The foot: "Abbrechen", "Anlegen".
    let pressed = dialog.foot(
        y,
        &[
            (id.with("cancel"), Action::plain(words.cancel())),
            (id.with("create"), Action::primary(words.create_profile())),
        ],
        palette,
        &mut state.focus,
    );
    match pressed {
        Some(0) => answer = Some(Answer::Close),
        Some(_) => answer = making.create(refused),
        None if submitted => answer = making.create(refused),
        None if dialog.let_go(&state.focus) => answer = Some(Answer::Close),
        None => {}
    }
    answer
}

#[cfg(test)]
mod tests {
    use super::*;

    fn offers() -> Vec<ProfileOffer> {
        ["Leise", "Ausgewogen", "Leistung"]
            .iter()
            .enumerate()
            .map(|(at, name)| ProfileOffer {
                id: name.to_lowercase(),
                name: (*name).to_owned(),
                running: at == 1,
            })
            .collect()
    }

    /// Opened on the running profile, or on the one it
    /// is opened for; an empty name said only after a try, a clash at once;
    /// "Anlegen" hands back the name and the profile copied, none for an
    /// empty profile.
    #[test]
    fn it_starts_on_a_copy_and_says_a_refused_name_when_it_is_time() {
        let mut making = Making::new(&offers(), None, false);
        assert_eq!(making.from, "ausgewogen");
        assert_eq!(
            Making::new(&offers(), Some("leistung"), true).from,
            "leistung"
        );
        assert_eq!(making.said(Some(NameRefusal::Empty)), None);
        assert_eq!(
            making.said(Some(NameRefusal::Taken)),
            Some(NameRefusal::Taken)
        );
        assert_eq!(making.create(Some(NameRefusal::Empty)), None);
        assert_eq!(
            making.said(Some(NameRefusal::Empty)),
            Some(NameRefusal::Empty)
        );
        making.name = "Abend".to_owned();
        assert_eq!(
            making.create(None),
            Some(Answer::Create {
                name: "Abend".to_owned(),
                from: Some("ausgewogen".to_owned()),
            })
        );
        making.empty = true;
        assert_eq!(
            making.create(None),
            Some(Answer::Create {
                name: "Abend".to_owned(),
                from: None,
            })
        );
    }
}
