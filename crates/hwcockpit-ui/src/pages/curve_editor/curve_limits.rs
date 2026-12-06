// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! What the outputs following a curve do with its duty, and the two things
//! about them decided here.
//!
//! - **Shown, not set**: the minimum, with the duties it cannot be given
//!   where there are any, and the stop threshold where it
//!   does something - on a fan that may stand still. They belong to the
//!   output, which several curves may follow.
//! - **Set here, per output**: whether it may stand still (F-031) - a box,
//!   stated and not offered for a pump (ADR-0019), off where the hardware
//!   cannot stop. Ticking it takes the right to manage (ADR-0225); a
//!   session without it may tick it all the same, and the page hands that
//!   to the command line run elevated, one prompt, instead of the draft
//!   (ADR-0263) - which the box says beforehand, rests while
//!   Windows asks, and says the refusal of after. An undecided standstill
//!   shows cleared there, as not allowed (`Standing::shown_allowed`, decided
//!   on 2026-11-12) -, and what it does without a reading
//!   (ADR-0025): the
//!   board's own control or a fixed duty, held to the output's floor on the
//!   way out ([`fixed_taken`]); a pump runs at a hundred, stated, and an
//!   output nothing regulates once handed back offers full in place of the
//!   board's control (ADR-0250). What the
//!   service refused about it stands at its field, in `bad`. An output's
//!   name is said only where two are to be told apart.
//! - **Where the rest is set** (ADR-0108): the sentence, and a way to the
//!   card of each output that follows on the page "Ausgänge", with its two
//!   ramps read out of the draft - to the page where none follows.
//!
//! To a screen reader (`shell/access.rs`) a refusal is an alert as it
//! appears; the two fields of an output's error behaviour are described by
//! the sentence that says what it does, and while the service refuses it
//! are invalid and point at each refusal before it.

use egui::{Id, Rect, Ui, pos2, vec2};

use super::form::{self, CONTROL_LINE, Column, HINT_GAP, LINE_GAP, NUMBER_LINE};
use super::parameters::{Asked, Ctx};
use crate::components::select::{self, Select};
use crate::components::tick;
use crate::curves::derivations::{Fallback, Standing};
use crate::curves::shape::{Shaping, fixed_fallback, has_unreachable};
use crate::look::{self, size};
use crate::shell::State;
use crate::shell::text::{Face, Text};

/// The duty a fixed error behaviour starts at (`FALLBACK_START`): what
/// every output did without a reading until ADR-0025.
const FALLBACK_START: f64 = 100.0;

/// What the outputs say, handed in by the column.
pub(crate) struct Limits<'a> {
    pub(crate) shape: &'a Shaping,
    pub(crate) standing: &'a [Standing],
    pub(crate) fallbacks: &'a [Fallback],
    /// Each following output's ramps in seconds, rise and fall, in the
    /// order of `standing`.
    pub(crate) ramps: &'a [(Option<f64>, Option<f64>)],
    /// Whether the session may manage, which allowing an output to stand
    /// still takes (ADR-0225).
    pub(crate) manage: bool,
    /// The output being allowed to stand still by the command line run
    /// elevated, while Windows asks (ADR-0263).
    pub(crate) elevating: Option<&'a str>,
    /// Why the last such change did not happen, by the output.
    pub(crate) elevation_refused: Option<(&'a str, crate::bridge::FailureCode)>,
}

/// A stored limit in per cent a second as seconds for the full range, to a
/// tenth (as `crate::outputs::ramp_seconds`); nothing for none and
/// for what is none in effect.
pub(crate) fn ramp_seconds(per_second: Option<f32>) -> Option<f64> {
    let per_second = f64::from(per_second?);
    if !per_second.is_finite() || per_second <= 0.0 {
        return None;
    }
    Some((1000.0 / per_second).round() / 10.0)
}

/// What a switch of one output's behaviour asks: only a
/// real switch, a fixed duty starting at a hundred.
#[expect(
    clippy::option_option,
    reason = "no switch, or a switch to the board's control or to a fixed duty, are three answers"
)]
pub(crate) fn chosen_fallback(control: &Fallback, fixed: bool) -> Option<Option<f64>> {
    match (fixed, control.fixed) {
        (true, None) => Some(Some(FALLBACK_START)),
        (false, Some(_)) => Some(None),
        _ => None,
    }
}

/// A fixed duty typed, held to the output's floor;
/// nothing where it is the duty already in force.
pub(crate) fn fixed_taken(control: &Fallback, typed: f64) -> Option<f64> {
    let held = fixed_fallback(typed, control.floor);
    (Some(held) != control.fixed).then_some(held)
}

/// A subheading of the section: a line of `line_soft` over it, padded 8 px
/// above and 12 px beside, in the small type in `ink_dim`.
/// Says where it ends.
fn subhead(ui: &Ui, column: Column, top: f32, words: &str, ctx: &Ctx<'_>) -> f32 {
    form::rule(ui, column.left, column.width, top, ctx.palette.line_soft);
    let y = top + 1.0 + form::FIELD_Y;
    let text = Text::new(
        ui.painter(),
        words,
        Face::Body,
        size::SMALL,
        0.0,
        ctx.palette.ink_dim,
    );
    text.paint_in_line(
        ui.painter(),
        pos2(column.inner_left(), y),
        form::hint_line(),
    );
    y + form::hint_line()
}

/// Draws the section from `top`; says where it ends.
#[expect(
    clippy::too_many_arguments,
    clippy::too_many_lines,
    reason = "the section's fields in the document's order"
)]
pub(crate) fn show(
    ui: &Ui,
    id: Id,
    column: Column,
    top: f32,
    limits: &Limits<'_>,
    ctx: &Ctx<'_>,
    state: &mut State,
    asked: &mut Vec<Asked>,
) -> f32 {
    let words = ctx.words;
    let palette = ctx.palette;
    let shape = limits.shape;
    let (left, width) = (column.inner_left(), column.inner_width());
    let y = top;

    // The minimum, and what it leaves out.
    let line = column.field(ui, y, false, palette);
    let load = |value: f64| {
        (
            words.reading(Some(value), "load"),
            words.unit("load", Some(value)),
        )
    };
    let (figure, unit) = load(shape.minimum);
    form::plain_line(
        ui,
        left,
        width,
        line,
        words.minimum(),
        &figure,
        &unit,
        palette,
    );
    let mut y = line + form::body_line();
    if has_unreachable(shape) {
        y += HINT_GAP;
        y += form::hint(
            ui,
            &words.unreachable(shape.minimum, shape.may_stop, words.si_percent()),
            left,
            width,
            y,
            palette.ink_faint,
        );
    }
    let mut y = y + form::FIELD_Y;

    // The stop, where it does something.
    if let Some(stop) = shape.stop.filter(|_| shape.may_stop) {
        let line = column.field(ui, y, true, palette);
        let (figure, unit) = load(stop);
        form::plain_line(ui, left, width, line, words.stop(), &figure, &unit, palette);
        let mut bottom = line + form::body_line() + HINT_GAP;
        bottom += form::hint(
            ui,
            &words.stops_below(stop, words.si_percent()),
            left,
            width,
            bottom,
            palette.ink_faint,
        );
        y = bottom + form::FIELD_Y;
    }

    // Standing still, per output.
    if !limits.standing.is_empty() {
        y = subhead(ui, column, y, words.standing(), ctx);
        let many = limits.standing.len() > 1;
        for (index, control) in limits.standing.iter().enumerate() {
            // The first under the subheading keeps to it; the next ones are
            // fields after a field.
            let line = if index == 0 {
                y + look::SPACE[1]
            } else {
                column.field(ui, y, true, palette)
            };
            let bottom = if control.pump {
                line + form::hint(
                    ui,
                    &words.pump_never_stands(many.then_some(control.name.as_str())),
                    left,
                    width,
                    line,
                    palette.ink_faint,
                )
            } else {
                // Without the right to manage an undecided standstill shows
                // as not allowed (decided on 2026-11-12).
                let shown = control.shown_allowed(limits.manage);
                let mut on = shown;
                // Allowing takes the right to manage, taking it back does
                // not (ADR-0225): without it ticking the
                // box is the command line's, run elevated, which the box
                // says beforehand (ADR-0263).
                let held_back = control.capable && !shown && !limits.manage;
                let asking = limits.elevating == Some(control.id.as_str());
                if tick::check(
                    ui,
                    id.with(("standing", index)),
                    pos2(left, line),
                    words.may_stand(),
                    &mut on,
                    control.capable && !asking,
                    palette,
                    state,
                ) {
                    asked.push(Asked::Standing(control.id.clone(), on));
                }
                if many {
                    // The output's name beside the box.
                    let name = Text::new(
                        ui.painter(),
                        &control.name,
                        Face::Body,
                        size::BODY,
                        0.0,
                        palette.ink_dim,
                    );
                    name.paint_in_line(
                        ui.painter(),
                        pos2(left + width - name.width(), line),
                        form::body_line(),
                    );
                }
                let mut bottom = line + form::body_line() + HINT_GAP;
                // Locked as not allowed while the fan stands at nought
                // today: the sentence says both, rather than a cleared box
                // above "0 % means it stands" (decided on 2026-11-12).
                let why = if held_back && control.undecided && control.allowed {
                    words.standing_undecided()
                } else {
                    control.why(words)
                };
                bottom += form::hint(ui, why, left, width, bottom, palette.ink_faint);
                if held_back {
                    bottom += HINT_GAP;
                    bottom += form::hint(
                        ui,
                        words.needs_manage_standing(),
                        left,
                        width,
                        bottom,
                        palette.ink_faint,
                    );
                }
                // Why the command line did not allow it, the box as it was:
                // an alert as it appears (ADR-0263).
                if let Some((_, code)) = limits
                    .elevation_refused
                    .filter(|(refused, _)| *refused == control.id)
                {
                    bottom += HINT_GAP;
                    let tall = form::hint(
                        ui,
                        &words.floor_refusal(&code.to_string(), ""),
                        left,
                        width,
                        bottom,
                        palette.bad,
                    );
                    crate::shell::access::live(
                        ui,
                        Rect::from_min_size(pos2(left, bottom), vec2(width, tall)),
                        crate::shell::access::Tone::Alert,
                    );
                    bottom += tall;
                }
                bottom
            };
            y = bottom + form::FIELD_Y;
        }
    }

    // What each does without a reading.
    if !limits.fallbacks.is_empty() {
        y = subhead(ui, column, y, words.fallback(), ctx);
        y += HINT_GAP;
        y += form::hint(ui, words.fallback_when(), left, width, y, palette.ink_faint);
        let many = limits.fallbacks.len() > 1;
        for (index, control) in limits.fallbacks.iter().enumerate() {
            let label = if many {
                control.name.as_str()
            } else {
                words.fallback_choice()
            };
            // The first under the sentence keeps to it.
            let line = if index == 0 {
                y + look::SPACE[2]
            } else {
                column.field(ui, y, true, palette)
            };
            let mut bottom;
            if control.pump {
                let (figure, unit) = load(100.0);
                form::plain_line(ui, left, width, line, label, &figure, &unit, palette);
                bottom = line + form::body_line() + HINT_GAP;
                bottom += form::hint(
                    ui,
                    &words.fallback_pump(&control.id),
                    left,
                    width,
                    bottom,
                    palette.ink_faint,
                );
            } else {
                form::name(ui, label, left, line + 1.85, palette);
                let names = vec![
                    control.without_fixed(words),
                    words.fallback_fixed().to_owned(),
                ];
                let wide = select::width(ui.painter(), &names, 0.6 * width);
                let fixed = control.fixed.is_some();
                if let Some(picked) = select::show_kept(
                    ui,
                    id.with(("fallback", index)),
                    Rect::from_min_size(
                        pos2(left + width - wide, line),
                        vec2(wide, select::HEIGHT),
                    ),
                    &Select {
                        names: &names,
                        chosen: usize::from(fixed),
                        enabled: true,
                        groups: &[],
                    },
                    palette,
                    &mut state.focus,
                ) && let Some(next) = chosen_fallback(control, picked == 1)
                {
                    asked.push(Asked::Fallback(control.id.clone(), next));
                }
                bottom = line + CONTROL_LINE;
                if let Some(duty) = control.fixed {
                    bottom += LINE_GAP;
                    if let Some(typed) = form::number_line(
                        ui,
                        id.with(("duty", index)),
                        left,
                        width,
                        bottom,
                        words.output_column(),
                        &crate::words::shared::as_written(duty),
                        words.si_percent(),
                        crate::components::number_field::Spin::by(1.0)
                            .within(Some(control.floor), Some(100.0)),
                        palette,
                        state,
                    ) && let Some(held) = fixed_taken(control, typed)
                    {
                        asked.push(Asked::Fallback(control.id.clone(), Some(held)));
                    }
                    bottom += NUMBER_LINE;
                }
                bottom += HINT_GAP;
                let why = control.why(words);
                bottom += form::hint(ui, &why, left, width, bottom, palette.ink_faint);
                // What the two fields point at: every
                // refusal, then the sentence; invalid while refused.
                let described: Vec<String> = control
                    .refused
                    .iter()
                    .map(|refused| words.refused_here(refused))
                    .chain(std::iter::once(why))
                    .collect();
                let refused = !control.refused.is_empty();
                crate::shell::access::pointed(
                    ui,
                    id.with(("fallback", index)),
                    refused,
                    &described,
                );
                if control.fixed.is_some() {
                    crate::shell::access::pointed(
                        ui,
                        id.with(("duty", index)),
                        refused,
                        &described,
                    );
                }
                for refused in &control.refused {
                    bottom += HINT_GAP;
                    let tall = form::hint(
                        ui,
                        &words.refused_here(refused),
                        left,
                        width,
                        bottom,
                        palette.bad,
                    );
                    // The refusal is an alert.
                    crate::shell::access::live(
                        ui,
                        Rect::from_min_size(pos2(left, bottom), vec2(width, tall)),
                        crate::shell::access::Tone::Alert,
                    );
                    bottom += tall;
                }
            }
            y = bottom + form::FIELD_Y;
        }
    }

    // Where the rest is set: the sentence, and the way to each card.
    let mut y = y + form::hint(
        ui,
        words.control_params_elsewhere(),
        left,
        width,
        y,
        palette.ink_faint,
    );
    y += look::SPACE[1];
    if limits.standing.is_empty() {
        let (rect, followed) = form::link(
            ui,
            id.with("card"),
            &words.set_at_fan(None),
            left,
            y,
            palette,
            state,
        );
        if followed {
            asked.push(Asked::Card(None));
        }
        y = rect.max.y + (form::hint_line() - rect.height());
    } else {
        let many = limits.standing.len() > 1;
        for (index, control) in limits.standing.iter().enumerate() {
            if index > 0 {
                y += look::SPACE[0];
            }
            let words_said = words.set_at_fan(many.then_some(control.name.as_str()));
            let (rect, followed) = form::link(
                ui,
                id.with(("card", index)),
                &words_said,
                left,
                y,
                palette,
                state,
            );
            if followed {
                asked.push(Asked::Card(Some(control.id.clone())));
            }
            let (rise, fall) = limits.ramps.get(index).copied().unwrap_or((None, None));
            let ramps = Text::new(
                ui.painter(),
                &words.ramps_said(rise, fall),
                Face::Body,
                size::SMALL,
                0.0,
                palette.ink_faint,
            );
            // Beside the way, or under it where the line has no room.
            let beside = rect.max.x + look::SPACE[3];
            if beside + ramps.width() <= left + width + 0.01 {
                ramps.paint_in_line(ui.painter(), pos2(beside, y), form::hint_line());
                y += form::hint_line();
            } else {
                y += form::hint_line() + look::SPACE[0];
                ramps.paint_in_line(ui.painter(), pos2(left, y), form::hint_line());
                y += form::hint_line();
            }
        }
    }
    y + look::SPACE[4]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn a_fallback(fixed: Option<f64>) -> Fallback {
        Fallback {
            id: "lpc/nct6798d/fan/2".to_owned(),
            name: "Gehäuse".to_owned(),
            pump: false,
            unregulated: false,
            fixed,
            floor: 20.0,
            refused: Vec::new(),
        }
    }

    /// Only a real switch is reported, a fixed duty
    /// starting at a hundred; a typed duty is held to the floor, and the one
    /// in force is no change.
    #[test]
    fn the_error_behaviour_is_switched_and_held_to_its_floor() {
        assert_eq!(chosen_fallback(&a_fallback(None), true), Some(Some(100.0)));
        assert_eq!(chosen_fallback(&a_fallback(None), false), None);
        assert_eq!(chosen_fallback(&a_fallback(Some(60.0)), false), Some(None));
        assert_eq!(chosen_fallback(&a_fallback(Some(60.0)), true), None);
        assert_eq!(fixed_taken(&a_fallback(Some(60.0)), 10.0), Some(20.0));
        assert_eq!(fixed_taken(&a_fallback(Some(60.0)), 60.0), None);
        assert_eq!(fixed_taken(&a_fallback(Some(60.0)), 150.0), Some(100.0));
    }

    /// ADR-0250: an output nothing regulates once handed back offers full in
    /// place of its device's own control, and says so where no fixed duty is
    /// set; a fixed duty is said as on any other output.
    #[test]
    fn an_output_nothing_regulates_once_handed_back_offers_full() {
        let speech = crate::words::Speech::new(crate::words::locale::Locale::restore(
            Some("de"),
            None,
            "de-DE",
        ));
        let usb = |fixed: Option<f64>| Fallback {
            id: "hid/kraken-x/0/control/0".to_owned(),
            unregulated: true,
            ..a_fallback(fixed)
        };
        assert_eq!(usb(None).without_fixed(&*speech), "Volle Drehzahl");
        assert_eq!(usb(None).why(&*speech), speech.fallback_unregulated());
        assert_eq!(
            usb(Some(60.0)).why(&*speech),
            speech.fallback_why(Some(60.0), 20.0, "hid/kraken-x/0/control/0")
        );
        // The board's own control on a header, as before.
        assert_eq!(
            a_fallback(None).without_fixed(&*speech),
            "BIOS regelt selbst"
        );
        assert_eq!(
            a_fallback(None).why(&*speech),
            "Der Ausgang geht ans BIOS zurück; das BIOS regelt ihn selbst."
        );
    }

    /// The ramps as the card shows them: the seconds the full range takes,
    /// to a tenth, nothing for none.
    #[test]
    fn a_ramp_is_said_in_seconds() {
        assert_eq!(ramp_seconds(Some(100.0 / 30.0)), Some(30.0));
        assert_eq!(ramp_seconds(Some(100.0 / 12.3)), Some(12.3));
        assert_eq!(ramp_seconds(None), None);
        assert_eq!(ramp_seconds(Some(0.0)), None);
        let speech = crate::words::Speech::new(crate::words::locale::Locale::restore(
            Some("de"),
            None,
            "de-DE",
        ));
        assert_eq!(
            speech.ramps_said(None, Some(30.0)),
            "Anstieg aus · Abfall in 30 s"
        );
    }

    /// What the outputs cannot be given: the
    /// sentence only where there is something.
    #[test]
    fn the_unreachable_range_is_said_only_where_there_is_one() {
        let shape = |minimum: f64, may_stop: bool| Shaping {
            minimum,
            may_stop,
            ..Shaping::default()
        };
        assert!(!has_unreachable(&shape(0.0, true)));
        assert!(!has_unreachable(&shape(1.0, true)));
        assert!(has_unreachable(&shape(20.0, true)));
        assert!(has_unreachable(&shape(20.0, false)));
        assert!(has_unreachable(&shape(1.0, false)));
    }

    /// The way to where the output's
    /// parameters are set (ADR-0108), on the tests' window: a graph followed
    /// by the outputs `followers`, each named as given, the rear one falling
    /// over 30 s - its section of limits opened under its graph (ADR-0275).
    #[cfg(feature = "mock")]
    mod in_the_window {
        use egui::accesskit::Role;
        use serde_json::json;

        use crate::contents::tests::a_profile;
        use crate::curves::fixtures::a_control;
        use crate::pages::curve_editor::on_the_page::{a_graph, an_editor, outputs, unfold};
        use crate::testing::{Opening, Window};

        const FRONT: &str = "lpc/nct6798d/fan/1";
        const REAR: &str = "lpc/nct6798d/fan/2";

        fn followed_by(followers: &[(&str, &str)]) -> Window {
            followed_by_in(Opening::default(), followers)
        }

        /// The window of `opening`, tall enough for the limits under the
        /// curve's graph, its table and the bands over them.
        fn tall(opening: Opening) -> Opening {
            opening.size(1240.0, 1800.0)
        }

        /// The same, on a window opened as `opening` says.
        fn followed_by_in(opening: Opening, followers: &[(&str, &str)]) -> Window {
            let mut assignments = serde_json::Map::new();
            for (id, _) in followers {
                assignments.insert((*id).to_owned(), json!({ "mode": "curve", "curve": "c1" }));
            }
            let mut window = an_editor(
                tall(opening),
                json!({
                    "curves": [a_graph("c1", "Prozessor", 50.0, "temp/0")],
                    "controls": { REAR: { "params": { "step_down": 100.0 / 30.0 } } },
                    "profiles": [a_profile("p1", serde_json::Value::Object(assignments), "Alltag")],
                    "active_profile": "p1",
                }),
            );
            outputs(
                &mut window,
                followers
                    .iter()
                    .map(|(id, name)| a_control(id, json!({ "name": name })))
                    .collect(),
            );
            window
                .state
                .curve_editor
                .curves
                .choose(Some("c1".to_owned()));
            window.run(2);
            let limits = window.state.speech.limits();
            unfold(&mut window, limits);
            window
        }

        #[test]
        fn leads_from_the_curve_to_the_card_of_the_output_that_follows_it() {
            let mut window = followed_by(&[(REAR, "Heck")]);
            let speech = window.state.speech;
            // One output: the way is not named after it, the ramps stand
            // beside it.
            assert!(
                window
                    .texts()
                    .contains(&speech.ramps_said(None, Some(30.0))),
                "{:?}",
                window.texts()
            );
            window.press(Role::Button, &speech.set_at_fan(None));
            assert_eq!(
                window.state.route.page(),
                crate::shell::route::Page::Control
            );
            // The card of that output opened, and brought into view once
            // the page stands (`reveal`).
            assert_eq!(
                window.state.route.address(),
                format!("#/rules/outputs?open={REAR}")
            );
        }

        #[test]
        fn names_each_output_where_the_curve_drives_more_than_one() {
            let window = followed_by(&[(FRONT, "Front"), (REAR, "Heck")]);
            let speech = window.state.speech;
            assert!(
                window
                    .try_find(Role::Button, &speech.set_at_fan(Some("Front")))
                    .is_some()
            );
            assert!(
                window
                    .try_find(Role::Button, &speech.set_at_fan(Some("Heck")))
                    .is_some()
            );
        }

        /// Decided on 2026-11-12 (ADR-0225): a header fan nobody has
        /// decided about shows its box clear without the right to manage,
        /// and says what ticking it takes - Windows asking, the change
        /// carried out at once (ADR-0263): the box stays
        /// editable; with the right the box shows what the fan would do,
        /// ticked, and can be changed.
        #[test]
        fn an_undecided_standstill_is_not_allowed_and_asks_windows_without_the_right_to_manage() {
            use crate::mock::address::{Address, RightsWord};
            use egui::accesskit::Toggled;

            let the_box = |window: &Window| {
                let speech = window.state.speech;
                window.find(Role::CheckBox, speech.may_stand())
            };
            let window = followed_by(&[(REAR, "Heck")]);
            let speech = window.state.speech;
            let without = the_box(&window);
            assert!(!without.disabled, "{without:?}");
            assert_eq!(without.toggled, Some(Toggled::False), "{without:?}");
            assert!(crate::pages::curve_editor::on_the_page::says(
                &window,
                speech.needs_manage_standing()
            ));
            // The sentence beside it says that it is undecided and that the
            // fan stands at nought today, not only the latter.
            assert!(crate::pages::curve_editor::on_the_page::says(
                &window,
                speech.standing_undecided()
            ));

            let managing = Opening::default().address(Address {
                rights: RightsWord::Manage,
                ..Address::PLAIN
            });
            let window = followed_by_in(managing, &[(REAR, "Heck")]);
            let with = the_box(&window);
            assert!(!with.disabled, "{with:?}");
            assert_eq!(with.toggled, Some(Toggled::True), "{with:?}");
            assert!(!crate::pages::curve_editor::on_the_page::says(
                &window,
                speech.needs_manage_standing()
            ));
            assert!(!crate::pages::curve_editor::on_the_page::says(
                &window,
                speech.standing_undecided()
            ));
        }
    }
}
