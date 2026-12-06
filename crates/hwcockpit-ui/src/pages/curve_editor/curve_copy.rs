// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Copying a curve between profiles (ADR-0193), on the window's
//! one dialog frame, 440 px wide, both ways:
//!
//! - **"Aus anderem Profil kopieren …"**, over the list or in an empty
//!   profile: a profile and one of its curves are chosen, and the copy goes
//!   into the profile the page shows;
//! - **"In anderes Profil kopieren …"**, in a curve's menu: the curve is
//!   given, and the profile it goes to is chosen.
//!
//! The curve alone - its fans are chosen afterwards in the profile it went
//! to - with " (2)" on a name taken there, as the dialogue says; a
//! combination brings copies of the curves it combines, and the dialogue
//! names them. **Nothing is decided here**: "Kopieren" hands back which
//! curve goes into which profile ([`Answer`]). Opened fresh each time
//! ([`Copying::new`]); the keyboard lands on the choice of profile, its
//! first stop.
//!
//! To a screen reader (`shell/access.rs`) the dialog is named by its heading,
//! its list labelled by the text before it.

use egui::{Id, Rect, Ui, pos2, vec2};
use hwcockpit_config::CurveDef;

use super::profile_tabs::ProfileOffer;
use crate::components::select::{self, Select};
use crate::dialogs::shell::{self, Action, Spec};
use crate::look::{self, Palette, size};
use crate::shell::State;
use crate::shell::text::{Face, Text, line_height, wrapped};
use crate::words::Words;

/// How wide the dialogue stands.
const WIDTH: f32 = 440.0;

/// The form's gaps (6 px), and the foot's room above it (4 px).
const FORM_GAP: f32 = look::SPACE[2];
const FOOT_ABOVE: f32 = look::SPACE[1];

/// A choice's height: a list of choices padded 3 px (26 as measured).
const CHOICE_HEIGHT: f32 = 26.0;

/// What the dialogue keeps while it stands: where the copy goes or what is
/// copied, and the profile and the curve chosen.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Copying {
    /// Where the copy goes when a curve is to be chosen: the profile shown.
    pub(crate) into: Option<ProfileOffer>,
    /// The curve to copy, where the profile is to be chosen.
    pub(crate) curve: Option<CurveDef>,
    pub(crate) chosen_profile: String,
    pub(crate) chosen_curve: String,
}

impl Copying {
    /// Opened fresh: the other profile chosen - the running one where that
    /// is another, else the first - and its first curve.
    pub(crate) fn new(
        into: Option<ProfileOffer>,
        curve: Option<CurveDef>,
        profiles: &[ProfileOffer],
        curves_of: &dyn Fn(&str) -> Vec<CurveDef>,
    ) -> Self {
        let mut copying = Self {
            into,
            curve,
            chosen_profile: String::new(),
            chosen_curve: String::new(),
        };
        let others = copying.others(profiles);
        copying.chosen_profile = others
            .iter()
            .find(|each| each.running)
            .or_else(|| others.first())
            .map_or_else(String::new, |each| each.id.clone());
        copying.first_curve(curves_of);
        copying
    }

    /// The profiles a copy can come from or go to: every one but its own
    /// (`others`).
    pub(crate) fn others(&self, profiles: &[ProfileOffer]) -> Vec<ProfileOffer> {
        profiles
            .iter()
            .filter(|profile| match &self.curve {
                None => Some(&profile.id) != self.into.as_ref().map(|into| &into.id),
                Some(curve) => profile.id != curve.profile(),
            })
            .cloned()
            .collect()
    }

    /// The curves offered from the profile chosen, where a curve is to be
    /// chosen (`offered`).
    pub(crate) fn offered(&self, curves_of: &dyn Fn(&str) -> Vec<CurveDef>) -> Vec<CurveDef> {
        if self.curve.is_some() {
            Vec::new()
        } else {
            curves_of(&self.chosen_profile)
        }
    }

    /// The curve chosen goes back to the first offered, as it does when the
    /// profile chosen changes.
    fn first_curve(&mut self, curves_of: &dyn Fn(&str) -> Vec<CurveDef>) {
        self.chosen_curve = self
            .offered(curves_of)
            .first()
            .map_or_else(String::new, |curve| curve.id().to_owned());
    }

    /// The curve that will be copied, and the profile it goes to (`copied`,
    /// `target`).
    pub(crate) fn copied(&self, curves_of: &dyn Fn(&str) -> Vec<CurveDef>) -> Option<CurveDef> {
        self.curve.clone().or_else(|| {
            self.offered(curves_of)
                .into_iter()
                .find(|each| each.id() == self.chosen_curve)
        })
    }

    pub(crate) fn target(&self, profiles: &[ProfileOffer]) -> Option<ProfileOffer> {
        match &self.curve {
            None => self.into.clone(),
            Some(_) => self
                .others(profiles)
                .into_iter()
                .find(|each| each.id == self.chosen_profile),
        }
    }
}

/// What the dialogue answers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Answer {
    /// "Kopieren": this curve into this profile.
    Copy {
        curve: String,
        profile: String,
    },
    Close,
}

/// Draws the dialogue over the window; says what it answered.
#[expect(
    clippy::too_many_lines,
    reason = "the dialogue's parts in the document's order"
)]
pub(crate) fn show(
    ui: &Ui,
    copying: &mut Copying,
    profiles: &[ProfileOffer],
    curves_of: &dyn Fn(&str) -> Vec<CurveDef>,
    name_of: &dyn Fn(&str) -> String,
    palette: &Palette,
    state: &mut State,
) -> Option<Answer> {
    let id = Id::NULL.with("curve copy");
    let speech = state.speech;
    let words: &dyn Words = &*speech;
    let screen = ui.ctx().content_rect();
    let (_, inner) = shell::widths(screen, WIDTH);
    let measure = ui.painter().clone();
    let small_line = line_height(size::SMALL);
    let note_line = line_height(size::NOTE);
    let others = copying.others(profiles);
    let offered = copying.offered(curves_of);
    let copied = copying.copied(curves_of);
    let target = copying.target(profiles);
    let note = |text: &str| {
        wrapped(
            &measure,
            text,
            Face::Body,
            size::NOTE,
            palette.ink_dim,
            inner,
            0.0,
        )
    };
    let takes = target
        .as_ref()
        .map(|target| note(&words.copy_takes(&target.name)));
    let brings = copied.as_ref().and_then(|copied| match copied {
        CurveDef::Mix { curves, .. } if !curves.is_empty() => {
            let names: Vec<String> = curves.iter().map(|input| name_of(input)).collect();
            let names: Vec<&str> = names.iter().map(String::as_str).collect();
            Some(note(&words.copy_brings_inputs(&names)))
        }
        _ => None,
    });
    let empty = copying.curve.is_none() && offered.is_empty();
    // The form's parts, each with the gap before it.
    #[expect(clippy::cast_precision_loss, reason = "a few lines")]
    let lines = |said: &Option<Vec<Text>>| {
        said.as_ref()
            .map_or(0.0, |said| FORM_GAP + note_line * said.len() as f32)
    };
    let curve_part = if copying.curve.is_none() {
        FORM_GAP + small_line + FORM_GAP + if empty { note_line } else { CHOICE_HEIGHT }
    } else {
        0.0
    };
    let content = line_height(size::HEAD)
        + shell::GAP
        + small_line
        + FORM_GAP
        + CHOICE_HEIGHT
        + curve_part
        + lines(&takes)
        + lines(&brings)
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
    let heading = copying.curve.as_ref().map_or_else(
        || words.copy_from_title().to_owned(),
        |curve| words.copy_to_title(curve.name()),
    );
    let mut y = dialog.heading(&heading, palette);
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
    let look = select::Look {
        font: size::TEXT,
        behind: Some(palette.bg_panel),
    };

    // The profile: where it comes from, or where it goes.
    let label = if copying.curve.is_none() {
        words.copy_from_label()
    } else {
        words.copy_into_label()
    };
    caps(label).paint_in_line(&dialog.painter, pos2(left, y), small_line);
    y += small_line + FORM_GAP;
    let names: Vec<String> = others
        .iter()
        .map(|each| words.profile_offered(&each.name, each.running))
        .collect();
    let chosen = others
        .iter()
        .position(|each| each.id == copying.chosen_profile)
        .unwrap_or(0);
    if let Some(picked) = select::show_kept_quiet(
        &dialog.sheet,
        id.with("profile"),
        Rect::from_min_size(pos2(left, y), vec2(inner, CHOICE_HEIGHT)),
        &Select {
            names: &names,
            chosen,
            enabled: true,
            groups: &[],
        },
        palette,
        &mut state.focus,
        look,
    ) && let Some(profile) = others.get(picked)
        && profile.id != copying.chosen_profile
    {
        copying.chosen_profile.clone_from(&profile.id);
        copying.first_curve(curves_of);
    }
    // Ringed whenever it has the keyboard - as the dialog opens, and after
    // a press as well.
    state.focus.ring_focused(
        &dialog.sheet,
        id.with("profile"),
        crate::shell::focus::Ring::around(
            Rect::from_min_size(pos2(left, y), vec2(inner, CHOICE_HEIGHT)),
            4.0,
        ),
    );
    y += CHOICE_HEIGHT;

    // The curve, where one is to be chosen.
    if copying.curve.is_none() {
        y += FORM_GAP;
        caps(words.curve_to_copy()).paint_in_line(&dialog.painter, pos2(left, y), small_line);
        y += small_line + FORM_GAP;
        if empty {
            Text::new(
                &dialog.painter,
                words.profile_without_curve(),
                Face::Body,
                size::NOTE,
                0.0,
                palette.ink_dim,
            )
            .paint_in_line(&dialog.painter, pos2(left, y), note_line);
            y += note_line;
        } else {
            let names: Vec<String> = offered
                .iter()
                .map(|each| {
                    format!(
                        "{} ({})",
                        each.name(),
                        words.curve_kind(crate::curves::math::kind_of(each))
                    )
                })
                .collect();
            let chosen = offered
                .iter()
                .position(|each| each.id() == copying.chosen_curve)
                .unwrap_or(0);
            if let Some(picked) = select::show_kept_quiet(
                &dialog.sheet,
                id.with(("curve", copying.chosen_profile.as_str())),
                Rect::from_min_size(pos2(left, y), vec2(inner, CHOICE_HEIGHT)),
                &Select {
                    names: &names,
                    chosen,
                    enabled: true,
                    groups: &[],
                },
                palette,
                &mut state.focus,
                look,
            ) && let Some(curve) = offered.get(picked)
            {
                curve.id().clone_into(&mut copying.chosen_curve);
            }
            y += CHOICE_HEIGHT;
        }
    }

    // What the copy takes along, and what a combination brings.
    for said in [&takes, &brings].into_iter().flatten() {
        y += FORM_GAP;
        for text in said {
            text.paint_in_line(&dialog.painter, pos2(left, y), note_line);
            y += note_line;
        }
    }
    y += FORM_GAP + FOOT_ABOVE;

    // The foot: "Abbrechen", "Kopieren" - switched off with nothing to copy
    // or nowhere to put it.
    let refused = copied.is_none() || target.is_none();
    let pressed = dialog.foot(
        y,
        &[
            (id.with("cancel"), Action::plain(words.cancel())),
            (
                id.with("copy"),
                Action::primary(words.copy()).disabled(refused),
            ),
        ],
        palette,
        &mut state.focus,
    );
    match (pressed, copied, target) {
        (Some(0), _, _) => Some(Answer::Close),
        (Some(_), Some(copied), Some(target)) => Some(Answer::Copy {
            curve: copied.id().to_owned(),
            profile: target.id,
        }),
        (None, _, _) if dialog.let_go(&state.focus) => Some(Answer::Close),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::curves::copying::curves_in;
    use crate::curves::editor::tests::config;

    fn offers() -> Vec<ProfileOffer> {
        super::super::profile_tabs::profile_offers_of(Some(&config()))
    }

    /// From the profile shown, the other profile and its
    /// first curve are chosen, the copy going into the one shown; for a
    /// given curve, the profile it goes to is chosen among the others.
    #[test]
    fn it_chooses_the_other_profile_and_its_first_curve() {
        let config = config();
        let curves_of = |profile: &str| -> Vec<CurveDef> {
            curves_in(Some(&config), Some(profile))
                .into_iter()
                .cloned()
                .collect()
        };
        let quiet = offers().into_iter().find(|each| each.id == "quiet");
        let copying = Copying::new(quiet, None, &offers(), &curves_of);
        assert_eq!(copying.chosen_profile, "loud");
        assert_eq!(copying.chosen_curve, "loud-flat");
        assert_eq!(
            copying
                .copied(&curves_of)
                .map(|curve| curve.id().to_owned()),
            Some("loud-flat".to_owned())
        );
        assert_eq!(
            copying.target(&offers()).map(|each| each.id),
            Some("quiet".to_owned())
        );

        let given = config.curves.first().cloned();
        let copying = Copying::new(None, given, &offers(), &curves_of);
        assert_eq!(
            copying
                .others(&offers())
                .iter()
                .map(|each| each.id.as_str())
                .collect::<Vec<_>>(),
            ["loud"]
        );
        assert_eq!(
            copying.target(&offers()).map(|each| each.id),
            Some("loud".to_owned())
        );
        assert_eq!(copying.offered(&curves_of).len(), 0);
    }
}
