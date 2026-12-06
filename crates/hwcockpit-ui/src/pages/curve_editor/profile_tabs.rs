// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The profiles as tabs at the top of the page (ADR-0193 and
//! 2).
//!
//! A tab shows a profile and puts nothing in force: the page below is the
//! profile whose tab is chosen. The running profile's tab carries a green
//! dot; the tab shown is on `bg_panel` and underlined in the accent, or in
//! `warn` where it is not the running one. After the last, "+ Profil",
//! dashed, switched off where the draft holds as many profiles as the
//! service takes.
//!
//! **Each tab's menu "⋯"** (`components::menu`): "Aktivieren",
//! "Umbenennen" - also by double-clicking the tab -, "Kopieren als neues
//! Profil …" and "Löschen …". An entry that cannot be used now says why on
//! its second line and stays reachable (ADR-0051): "läuft bereits", "erst
//! übernehmen oder verwerfen", "läuft – erst ein anderes Profil
//! aktivieren".
//!
//! **Renaming happens in the tab** (ADR-0192): the field takes the tab's
//! place with its name selected; Enter or leaving the field puts the name
//! into the draft, Escape leaves it as it was, a name taken is refused with
//! its reason under the field - and the row grows with it, every tab
//! stretched to the tallest.
//!
//! **Nothing is decided here**: the page hands in the profiles, what refuses
//! each entry and how a name is judged, and gets back what was asked
//! ([`Asked`]).
//!
//! Where the tabs run out of room they go on in a second line, and "+
//! Profil" with them, 4 px apart both ways, each line as tall as its
//! tallest tab ([`flowed`]).
//!
//! To a screen reader (`shell/access.rs`) the tabs are a group
//! `PROFILE_TABS`, the one shown marked current, its menu named by
//! `profile_menu`, the field by `profile_name_for` and its refusal an
//! alert.

#![expect(
    clippy::indexing_slicing,
    reason = "indexes from before the lint; replaced by `get` and iterators when this file is next worked on"
)]
use egui::{CornerRadius, CursorIcon, Id, Rect, Sense, Shape, Stroke, Ui, pos2, vec2};

use super::MenuOf;
use crate::components::menu::{self, Align, Menu, Opening, Part, Spec};
use crate::components::text_field;
use crate::curves::profiles::{DeleteRefusal, NameRefusal};
use crate::look::{self, Palette, size};
use crate::shell::access::Told;
use crate::shell::focus::{Focus, Ring, activated};
use crate::shell::icons::{self, Icon};
use crate::shell::snapped;
use crate::shell::text::{Face, Text, line_height};
use crate::words::Words;

/// A tab's menu - 280 px wide, or the window's width less 32 px -, lined up
/// with its button's start.
const MENU: Spec = Spec {
    width: 280.0,
    align: Align::Start,
    most: None,
};

/// The name being edited in place of the tab's button (padded 2 px and 4 px,
/// its parts 2 px apart), the field as wide as a text field of twenty
/// characters at 12 px - 148 px, measured - and as tall as its line, its padding of 3 px and its
/// edge.
const NAMING_Y: f32 = look::SPACE[0];
const NAMING_X: f32 = look::SPACE[1];
const NAMING_GAP: f32 = look::SPACE[0];
const FIELD_WIDTH: f32 = 148.0;

/// What the row asks of the page.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Asked {
    /// A tab pressed: its profile shown.
    Show(String),
    /// "Aktivieren".
    Activate(String),
    /// A new name, typed in the tab; refused names never come here.
    Rename(String, String),
    /// "Kopieren als neues Profil …": the dialogue, copying this profile.
    Copy(String),
    /// "Löschen …": the question first.
    Delete(String),
    /// "+ Profil": the dialogue, copying the running profile.
    New,
}

/// What the row is handed besides the profiles: why "Aktivieren" cannot be
/// used, whether the draft is full, and how a name and a deletion are
/// judged.
pub(crate) struct Judged<'a> {
    pub(crate) activate_locked: Option<&'a str>,
    pub(crate) full: bool,
    pub(crate) refusal: &'a dyn Fn(&str, &str) -> Option<NameRefusal>,
    pub(crate) delete_refused: &'a dyn Fn(&str) -> Option<DeleteRefusal>,
}

/// What the row keeps from frame to frame: the profile whose name is being
/// edited, and what is typed (`renaming`, `typed`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct TabsState {
    pub(crate) renaming: Option<(String, String)>,
}

impl TabsState {
    /// Starts renaming a profile in its tab, its name selected.
    pub(crate) fn start(&mut self, ctx: &egui::Context, id: Id, profile: &ProfileOffer) {
        self.renaming = Some((profile.id.clone(), profile.name.clone()));
        text_field::take_selected(ctx, field_id(id, &profile.id), &profile.name);
    }
}

/// The field a profile is renamed in.
fn field_id(id: Id, profile: &str) -> Id {
    id.with(("naming", profile))
}

/// What refuses each entry of a profile's menu (`refusals`), and the menu.
pub(crate) fn menu_of(profile: &ProfileOffer, judged: &Judged<'_>, words: &dyn Words) -> Vec<Part> {
    let activate = if profile.running {
        Some(words.already_running())
    } else {
        judged.activate_locked
    };
    let copy = judged.full.then(|| words.profiles_full());
    let remove = match (judged.delete_refused)(&profile.id) {
        Some(DeleteRefusal::Running) => Some(words.delete_running()),
        Some(DeleteRefusal::Last) => Some(words.delete_last()),
        None => None,
    };
    vec![
        Part::refusable(words.activate(), activate),
        Part::refusable(words.profile_rename(), None),
        Part::refusable(words.profile_copy_as_new(), copy),
        Part::refusable(words.profile_delete_ask(), remove),
    ]
}

/// One profile, as a tab offers it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ProfileOffer {
    pub(crate) id: String,
    pub(crate) name: String,
    pub(crate) running: bool,
}

/// Every profile of the draft, the running one marked.
pub(crate) fn profile_offers_of(config: Option<&hwcockpit_config::Config>) -> Vec<ProfileOffer> {
    config.map_or_else(Vec::new, |config| {
        config
            .profiles
            .iter()
            .map(|profile| ProfileOffer {
                id: profile.id.clone(),
                name: profile.name.clone(),
                running: Some(&profile.id) == config.active_profile.as_ref(),
            })
            .collect()
    })
}

/// The profile the page shows: the one chosen, else the one
/// running, else the first.
pub(crate) fn shown_of<'a>(
    profiles: &'a [ProfileOffer],
    picked: Option<&str>,
) -> Option<&'a ProfileOffer> {
    profiles
        .iter()
        .find(|each| Some(each.id.as_str()) == picked)
        .or_else(|| profiles.iter().find(|each| each.running))
        .or_else(|| profiles.first())
}

/// The tab's button: padded 4 px above and below, 6 px at the right and 10 px
/// at the left, at least `TARGET` high, the dot and the name
/// 6 px apart; the dot 8 px.
const PICK_Y: f32 = look::SPACE[1];
const PICK_RIGHT: f32 = look::SPACE[2];
const PICK_LEFT: f32 = look::SPACE[4];
const DOT: f32 = 8.0;
const DOT_GAP: f32 = look::SPACE[2];

/// The menu's button, `TARGET` wide, its glyph at 13.33 px (the size of a
/// button's own type).
const MORE_GLYPH: f32 = 13.333;

/// The gap between the tabs (4 px), and "+ Profil"'s padding and
/// the gap between its glyph and its word.
const TAB_GAP: f32 = look::SPACE[1];
const ADD_X: f32 = look::SPACE[4];
const ADD_GLYPH_GAP: f32 = look::SPACE[1];

/// How tall the row stands without a name being refused in it: a tab and
/// the line under the row (30.30 as measured).
#[cfg(test)]
fn height() -> f32 {
    1.0 + line_height(size::BODY) + 2.0 * PICK_Y + 1.0
}

/// One tab, laid out: its width, how tall its content stands, and the
/// refusal said under its field where it is being renamed.
struct Tab {
    width: f32,
    pick_width: f32,
    content: f32,
    said: Option<Text>,
}

/// Draws the row across `place` from its top; says how tall it came out and
/// what was asked.
#[expect(
    clippy::too_many_lines,
    clippy::too_many_arguments,
    reason = "each tab with its menu's button and its menu, then the one that adds a profile, and the frame's keyboard"
)]
pub(crate) fn show(
    ui: &Ui,
    id: Id,
    place: Rect,
    profiles: &[ProfileOffer],
    shown: Option<&str>,
    judged: &Judged<'_>,
    kept: &mut TabsState,
    menu_open: &mut Option<(MenuOf, Menu)>,
    palette: &Palette,
    words: &dyn Words,
    focus: &mut Focus,
) -> (f32, Option<Asked>) {
    let painter = ui.painter().clone();
    let line = line_height(size::BODY);
    let pick_height = line + 2.0 * PICK_Y;
    let field_height = line_height(size::TEXT) + 2.0 * (3.0 + 1.0);
    let top = place.min.y;
    let mut asked = None;
    // A profile renamed that the draft no longer holds is renamed no more.
    if let Some((renamed, _)) = &kept.renaming
        && !profiles.iter().any(|each| &each.id == renamed)
    {
        kept.renaming = None;
    }
    let renamed_refusal = kept
        .renaming
        .as_ref()
        .and_then(|(profile, typed)| (judged.refusal)(typed, profile));

    // Each tab laid out first: the row stretches every tab to the tallest.
    let tabs: Vec<Tab> = profiles
        .iter()
        .map(|profile| {
            let here = Some(profile.id.as_str()) == shown;
            let renaming = kept
                .renaming
                .as_ref()
                .is_some_and(|(renamed, _)| *renamed == profile.id);
            if renaming {
                let said = renamed_refusal.map(|refusal| {
                    Text::new(
                        &painter,
                        words.profile_name_refused(refusal.code()),
                        Face::Body,
                        size::NOTE,
                        0.0,
                        palette.bad,
                    )
                });
                let inner = said
                    .as_ref()
                    .map_or(FIELD_WIDTH, |said| FIELD_WIDTH.max(said.width()));
                let content = 2.0 * NAMING_Y
                    + field_height
                    + said
                        .as_ref()
                        .map_or(0.0, |_| NAMING_GAP + line_height(size::NOTE));
                let pick_width = 2.0 * NAMING_X + inner;
                Tab {
                    width: 1.0 + pick_width + look::TARGET + 1.0,
                    pick_width,
                    content,
                    said,
                }
            } else {
                let face = if here { Face::Semibold } else { Face::Body };
                let name =
                    Text::new(&painter, &profile.name, face, size::BODY, 0.0, palette.ink).width();
                let dot = if profile.running { DOT + DOT_GAP } else { 0.0 };
                let pick_width = PICK_LEFT + dot + name + PICK_RIGHT;
                Tab {
                    width: 1.0 + pick_width + look::TARGET + 1.0,
                    pick_width,
                    content: pick_height,
                    said: None,
                }
            }
        })
        .collect();
    // "+ Profil" after the last tab, and where each of them stands: in
    // lines that wrap, each as tall as its tallest tab.
    let word = Text::new(
        &painter,
        words.add_profile(),
        Face::Body,
        size::BODY,
        0.0,
        palette.ink_dim,
    );
    let add_width = 1.0 + ADD_X + size::BODY + ADD_GLYPH_GAP + word.width() + ADD_X + 1.0;
    let widths: Vec<f32> = tabs
        .iter()
        .map(|tab| tab.width)
        .chain(std::iter::once(add_width))
        .collect();
    let places = flowed(&widths, place.width(), TAB_GAP);
    let rows = places.last().map_or(1, |(row, _)| row + 1);
    let contents: Vec<f32> = (0..rows)
        .map(|row| {
            tabs.iter()
                .zip(&places)
                .filter(|(_, (at, _))| *at == row)
                .map(|(tab, _)| tab.content)
                .fold(pick_height, f32::max)
        })
        .collect();
    let tops: Vec<f32> = contents
        .iter()
        .scan(top, |next, content| {
            let at = *next;
            *next += 1.0 + content + TAB_GAP;
            Some(at)
        })
        .collect();

    let corner = CornerRadius {
        nw: 6,
        ne: 6,
        sw: 0,
        se: 0,
    };
    for ((profile, laid), (row, offset)) in profiles.iter().zip(&tabs).zip(&places) {
        let here = Some(profile.id.as_str()) == shown;
        let face = if here { Face::Semibold } else { Face::Body };
        let (top, content) = (tops[*row], contents[*row]);
        let tab_height = 1.0 + content;
        let x = place.min.x + offset;
        let tab = Rect::from_min_size(pos2(x, top), vec2(laid.width, tab_height));
        let boxed = snapped(ui, tab);
        painter.rect_filled(boxed, corner, palette.line);
        let inner = Rect::from_min_max(
            pos2(boxed.min.x + 1.0, boxed.min.y + 1.0),
            pos2(boxed.max.x - 1.0, boxed.max.y),
        );
        painter.rect_filled(
            inner,
            CornerRadius {
                nw: 5,
                ne: 5,
                sw: 0,
                se: 0,
            },
            if here {
                palette.bg_panel
            } else {
                palette.bg_sunken
            },
        );
        if here {
            let under = if profile.running {
                palette.accent
            } else {
                palette.warn
            };
            painter.rect_filled(
                Rect::from_min_max(pos2(inner.min.x, inner.max.y - 2.0), inner.max),
                0.0,
                under,
            );
        }
        let pick = Rect::from_min_size(pos2(x + 1.0, top + 1.0), vec2(laid.pick_width, content));
        if here {
            // The current tab's button, in a contrast theme.
            crate::shell::focus::chosen(&painter, snapped(ui, pick), 0.0, palette);
        }
        let renaming = kept
            .renaming
            .as_ref()
            .is_some_and(|(renamed, _)| *renamed == profile.id);
        if renaming {
            // The field in the tab's place, its refusal under it.
            let field_rect = Rect::from_min_size(
                pos2(pick.min.x + NAMING_X, pick.min.y + NAMING_Y),
                vec2(FIELD_WIDTH, field_height),
            );
            let field = field_id(id, &profile.id);
            let mut typed = kept
                .renaming
                .as_ref()
                .map(|(_, typed)| typed.clone())
                .unwrap_or_default();
            let done = text_field::show(
                ui,
                field,
                field_rect,
                &mut typed,
                usize::MAX,
                None,
                palette,
                focus,
            );
            if let Some((_, kept_typed)) = kept.renaming.as_mut() {
                kept_typed.clone_from(&typed);
            }
            if let Some(said) = &laid.said {
                said.paint_in_line(
                    &painter,
                    pos2(field_rect.min.x, field_rect.max.y + NAMING_GAP),
                    line_height(size::NOTE),
                );
            }
            // Why the name is refused, said as it appears, an alert.
            crate::shell::access::region(
                ui,
                id.with(("rename said", &profile.id)),
                Rect::from_min_size(
                    pos2(field_rect.min.x, field_rect.max.y + NAMING_GAP),
                    vec2(field_rect.width(), line_height(size::NOTE)),
                ),
                crate::shell::access::Tone::Alert,
                laid.said.as_ref().map_or("", Text::text),
            );
            crate::components::number_field::name(
                ui,
                field,
                &words.profile_name_for(&profile.name),
            );

            if done.escaped {
                kept.renaming = None;
                ui.ctx().memory_mut(|memory| memory.surrender_focus(field));
            } else if done.done {
                // Enter, or the keyboard leaving the field.
                if (judged.refusal)(&typed, &profile.id).is_none() {
                    asked = Some(Asked::Rename(profile.id.clone(), typed));
                }
                kept.renaming = None;
                if done.entered {
                    ui.ctx().memory_mut(|memory| memory.surrender_focus(field));
                }
            }
        } else {
            let response = ui
                .interact(pick, id.with(("tab", &profile.id)), Sense::click())
                .on_hover_cursor(CursorIcon::PointingHand);
            focus.stop(ui, &response, Ring::around(pick, 0.0));
            // Named by the profile's name, the one shown marked current;
            // its dot hidden.
            Told::button(&profile.name).current(here).on(ui, &response);

            let ink = if here || response.hovered() {
                palette.ink
            } else {
                palette.ink_dim
            };
            let mut at = pick.min.x + PICK_LEFT;
            let middle = pick.min.y + pick_height / 2.0;
            if profile.running {
                painter.circle_filled(pos2(at + DOT / 2.0, middle), DOT / 2.0, palette.good);
                at += DOT + DOT_GAP;
            }
            Text::new(&painter, &profile.name, face, size::BODY, 0.0, ink).paint_in_line(
                &painter,
                pos2(at, pick.min.y + PICK_Y),
                line,
            );
            if response.double_clicked() {
                kept.start(ui.ctx(), id, profile);
            } else if activated(ui, &response, false) {
                asked = Some(Asked::Show(profile.id.clone()));
            }
        }
        // The menu's button, and its menu while it stands.
        let more = Rect::from_center_size(
            pos2(
                pick.max.x + look::TARGET / 2.0,
                top + 1.0 + pick_height / 2.0,
            ),
            vec2(look::TARGET, look::TARGET),
        );
        let which = MenuOf::Tab(profile.id.clone());
        let open = menu_open.as_ref().is_some_and(|(of, _)| *of == which);
        let trigger = ui
            .interact(more, id.with(("menu", &profile.id)), Sense::click())
            .on_hover_cursor(CursorIcon::PointingHand);
        focus.stop(
            ui,
            &trigger,
            menu::trigger_ring(open, Ring::around(more, look::RADIUS)),
        );
        Told::button(&words.profile_menu(&profile.name))
            .expanded(open)
            .popup(egui::accesskit::HasPopup::Menu)
            .on(ui, &trigger);

        icons::paint(
            ui,
            Icon::More,
            Rect::from_center_size(more.center(), vec2(MORE_GLYPH, MORE_GLYPH)),
            if trigger.hovered() || open {
                palette.ink
            } else {
                palette.ink_faint
            },
        );
        match menu::opening(ui, &trigger, open) {
            Some(Opening::Pressed) if open => *menu_open = None,
            Some(Opening::Pressed) => *menu_open = Some((which.clone(), Menu::pressed())),
            Some(Opening::Keyed) => *menu_open = Some((which.clone(), Menu::keyed())),
            None => {}
        }
        if let Some((of, state)) = menu_open.as_mut()
            && *of == which
        {
            let parts = menu_of(profile, judged, words);
            let shown_menu = menu::show(
                ui,
                id.with(("menu sheet", &profile.id)),
                more,
                &trigger,
                &parts,
                MENU,
                state,
                palette,
                focus,
            );
            match shown_menu.chosen {
                Some(0) => asked = Some(Asked::Activate(profile.id.clone())),
                Some(1) => kept.start(ui.ctx(), id, profile),
                Some(2) => asked = Some(Asked::Copy(profile.id.clone())),
                Some(3) => asked = Some(Asked::Delete(profile.id.clone())),
                _ => {}
            }
            if shown_menu.closed {
                *menu_open = None;
            }
        }
    }
    // "+ Profil", open and dashed; switched off where the draft is full.
    let (row, offset) = places.last().copied().unwrap_or((0, 0.0));
    let (top, tab_height) = (tops[row], 1.0 + contents[row]);
    let add = Rect::from_min_size(pos2(place.min.x + offset, top), vec2(add_width, tab_height));
    let response = ui
        .interact(
            add,
            id.with("add"),
            if judged.full {
                Sense::hover()
            } else {
                Sense::click()
            },
        )
        .on_hover_cursor(if judged.full {
            CursorIcon::NotAllowed
        } else {
            CursorIcon::PointingHand
        });
    // `NEW_PROFILE`, its "+ Profil" hidden.
    Told::button(words.new_profile())
        .disabled(judged.full)
        .on(ui, &response);
    // The tabs are a group named `PROFILE_TABS`.
    Told::group(egui::Role::Group, words.profile_tabs()).at(
        ui,
        id.with("tabs group"),
        Rect::from_min_max(place.min, pos2(place.max.x, add.max.y)),
    );

    if !judged.full {
        focus.stop(ui, &response, Ring::around(add, look::RADIUS));
    }
    let hot = response.hovered() && !judged.full;
    let edge = if hot { palette.accent } else { palette.line };
    let boxed = snapped(ui, add);
    let dashes = |from: egui::Pos2, to: egui::Pos2| {
        Shape::dashed_line(&[from, to], Stroke::new(1.0, edge), 3.0, 3.0)
    };
    painter.extend(dashes(
        pos2(boxed.min.x + 0.5, boxed.max.y),
        pos2(boxed.min.x + 0.5, boxed.min.y + 0.5),
    ));
    painter.extend(dashes(
        pos2(boxed.min.x + 0.5, boxed.min.y + 0.5),
        pos2(boxed.max.x - 0.5, boxed.min.y + 0.5),
    ));
    painter.extend(dashes(
        pos2(boxed.max.x - 0.5, boxed.min.y + 0.5),
        pos2(boxed.max.x - 0.5, boxed.max.y),
    ));
    let ink = if judged.full {
        palette.ink_faint
    } else if hot {
        palette.ink
    } else {
        palette.ink_dim
    };
    icons::paint(
        ui,
        Icon::Plus,
        Rect::from_min_size(
            pos2(
                add.min.x + 1.0 + ADD_X,
                top + 1.0 + (pick_height - size::BODY) / 2.0,
            ),
            vec2(size::BODY, size::BODY),
        ),
        ink,
    );
    Text::new(
        &painter,
        words.add_profile(),
        Face::Body,
        size::BODY,
        0.0,
        ink,
    )
    .paint_in_line(
        &painter,
        pos2(
            add.min.x + 1.0 + ADD_X + size::BODY + ADD_GLYPH_GAP,
            top + 1.0 + PICK_Y,
        ),
        line,
    );
    if !judged.full && activated(ui, &response, false) {
        asked = Some(Asked::New);
    }
    // The line under the row.
    painter.rect_filled(
        snapped(
            ui,
            Rect::from_min_size(
                pos2(place.min.x, top + tab_height),
                vec2(place.width(), 1.0),
            ),
        ),
        0.0,
        palette.line,
    );
    (top + tab_height + 1.0 - place.min.y, asked)
}

/// Where items `widths` wide stand in a row `room` wide that wraps, `gap`
/// apart both ways: each one's line and how far along
/// it, the next line begun where an item would run past the row's end - an
/// item wider than the row stands on a line of its own.
fn flowed(widths: &[f32], room: f32, gap: f32) -> Vec<(usize, f32)> {
    let mut line = 0;
    let mut x = 0.0;
    widths
        .iter()
        .map(|wide| {
            if x > 0.0 && x + wide > room + 0.01 {
                line += 1;
                x = 0.0;
            }
            let at = (line, x);
            x += wide + gap;
            at
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The tab chosen, else the running one, else the
    /// first - and one the draft no longer holds falls back the same way.
    #[test]
    fn the_tabs_go_on_in_a_second_line_where_they_run_out_of_room() {
        assert_eq!(
            flowed(&[100.0, 100.0, 80.0], 400.0, 4.0),
            [(0, 0.0), (0, 104.0), (0, 208.0)]
        );
        assert_eq!(
            flowed(&[100.0, 100.0, 80.0], 250.0, 4.0),
            [(0, 0.0), (0, 104.0), (1, 0.0)]
        );
        // Wider than the row: a line of its own.
        assert_eq!(flowed(&[300.0, 50.0], 250.0, 4.0), [(0, 0.0), (1, 0.0)]);
    }

    #[test]
    fn the_page_shows_the_chosen_profile_else_the_running_one() {
        let offers = vec![
            ProfileOffer {
                id: "a".to_owned(),
                name: "A".to_owned(),
                running: false,
            },
            ProfileOffer {
                id: "b".to_owned(),
                name: "B".to_owned(),
                running: true,
            },
        ];
        assert_eq!(
            shown_of(&offers, Some("a")).map(|each| each.id.as_str()),
            Some("a")
        );
        assert_eq!(
            shown_of(&offers, None).map(|each| each.id.as_str()),
            Some("b")
        );
        assert_eq!(
            shown_of(&offers, Some("gone")).map(|each| each.id.as_str()),
            Some("b")
        );
        assert!((height() - 30.30).abs() < 0.01);
    }

    /// Every profile is offered, the one running marked; nothing without a
    /// draft.
    #[test]
    fn offers_every_profile_and_marks_the_one_running() {
        use crate::contents::tests::{a_config, a_profile};
        let config = a_config(serde_json::json!({
            "profiles": [
                a_profile("p1", serde_json::json!({}), "Ausgewogen"),
                a_profile("p2", serde_json::json!({}), "Leistung"),
            ],
            "active_profile": "p1",
        }));
        let offer = |id: &str, name: &str, running: bool| ProfileOffer {
            id: id.to_owned(),
            name: name.to_owned(),
            running,
        };
        assert_eq!(
            profile_offers_of(Some(&config)),
            [
                offer("p1", "Ausgewogen", true),
                offer("p2", "Leistung", false)
            ]
        );
        assert_eq!(profile_offers_of(None), []);
    }
}
