// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The bands between the head of the page and its cards, in the order they
//! are read:
//!
//! 1. every output is with the BIOS (ADR-0037) - the whole machine;
//! 2. another program is writing to some outputs (ADR-0065), one card and one
//!    button for all of them;
//! 3. a chip behind an EC window waits for somebody to agree to its first
//!    takeover (ADR-0173), a question per chip with the accent's edge, a
//!    decision owed and not a fault;
//! 4. an output nothing can check beforehand - a pump, or one without a
//!    speed signal, on a chip no proof has passed on here - waits for
//!    somebody to agree to its takeover (ADR-0252), a question per output as
//!    for a chip, with the way to a proof run beside its answer where the
//!    chip has a fan output with a speed signal;
//! 5. the last request did not go through.
//!
//! Each a banner (`curve_findings::frame`); the first
//! and the last are a sentence beside the glyph (`curve_findings::banner`),
//! the others set down the page - heading, sentence, button - 6 px
//! apart. Nothing here is worked out: the view hands each band the one fact
//! that draws it, and the presses go back to it.

use egui::{Id, Rect, Ui, pos2, vec2};
use hwcockpit_config::FanRole;
use hwcockpit_ipc::ControlInfo;

use super::head::{act, act_size};
use crate::components::explain;
use crate::look::{self, Palette, size};
use crate::outputs::Lists;
use crate::owed::{Known, tachometer_of};
use crate::pages::curve_editor::curve_findings::{banner, frame};
use crate::shell::State;
use crate::shell::access;
use crate::shell::icons::{self, Icon};
use crate::shell::text::{Face, line_height, wrapped};
use crate::words::Words;

/// The banner's padding (8 px above and below, 12 px beside) beside its
/// edge of 3 px.
const PAD_Y: f32 = look::SPACE[3];
const PAD_X: f32 = look::SPACE[5];

/// One chip asked about: its prefix and its model.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Asked {
    pub(super) prefix: String,
    pub(super) model: String,
}

/// One output asked about (ADR-0252): the output and its chip, by the
/// identifiers the layout and the description name; its name; whether it is
/// a pump, the reason its question gives; and the fan output of its chip a
/// proof run can be started on, where the chip has one with a speed signal.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct AskedOutput {
    pub(super) control: String,
    pub(super) chip: String,
    pub(super) name: String,
    pub(super) pump: bool,
    pub(super) proof: Option<String>,
}

/// What the bands are handed.
#[expect(
    clippy::struct_excessive_bools,
    reason = "each a fact the view hands in"
)]
pub(super) struct Bands<'a> {
    pub(super) released: bool,
    pub(super) foreign: usize,
    /// Of those, the outputs another program was left with, their
    /// hand-back refused (`foreign_unreturned`, ADR-0272): the band then
    /// claims no hand-back to the BIOS that did not happen.
    pub(super) unreturned: usize,
    pub(super) can_operate: bool,
    /// Whether the session may manage: without it, a consent is given by
    /// the command line run elevated, and the band says so (ADR-0262).
    pub(super) can_manage: bool,
    pub(super) busy: bool,
    pub(super) deciding: bool,
    pub(super) owed: bool,
    pub(super) asked: &'a [Asked],
    /// The outputs that wait for a consent of their own (ADR-0252).
    pub(super) outputs: &'a [AskedOutput],
    /// Whether a calibration, a proof run or an identification holds the
    /// bench: the way to a proof run waits for it.
    pub(super) bench_busy: bool,
    pub(super) trouble: Option<&'a str>,
}

/// What was pressed in the bands.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Pressed {
    /// Every output another program has taken, asked back.
    Reclaim,
    /// One chip's first takeover agreed to, by its prefix.
    Give(String),
    /// One output's takeover agreed to, by its chip's prefix and the
    /// output (ADR-0252).
    GiveOutput { chip: String, control: String },
    /// The proof run's dialog opened on this fan output, the way out of a
    /// question about an output beside it (ADR-0252).
    Prove(String),
}

/// What the band over the outputs another program writes to says of them:
/// that HardwareCockpit gave them to the BIOS where it did, and that the other
/// program alone drives those whose hand-back was refused
/// (`foreign_unreturned`, ADR-0272) - never a hand-back that did not happen
/// (found on 2026-11-20).
pub(super) fn foreign_why(bands: &Bands<'_>, words: &dyn Words) -> String {
    if bands.unreturned == 0 {
        words.foreign_write_why()
    } else {
        words.foreign_unreturned_why(bands.foreign, bands.unreturned)
    }
}

/// Draws the bands that stand across `column` from `top`, each followed by
/// the page's gap; says how far they reach, and what was pressed.
#[expect(
    clippy::too_many_arguments,
    reason = "the bands, their place and the frame's state"
)]
pub(super) fn show(
    ui: &Ui,
    id: Id,
    column: Rect,
    top: f32,
    bands: &Bands<'_>,
    palette: &Palette,
    words: &dyn Words,
    state: &mut State,
) -> (f32, Option<Pressed>) {
    let mut y = top;
    let mut pressed = None;
    let place = |y: f32| Rect::from_min_size(pos2(column.min.x, y), vec2(column.width(), 0.0));
    if bands.released {
        // A status region: said as it appears - the banner of the warning's
        // edge is that region itself (`banner`).
        let (height, _) = banner(
            ui,
            id.with("released"),
            place(y),
            palette.warn,
            words.released_now_why(),
            None,
            palette,
            &mut state.focus,
        );
        y += height + look::GAP;
    }
    if bands.foreign > 0 {
        let word = if bands.foreign == 1 {
            words.foreign_write_reclaim().to_owned()
        } else {
            words.foreign_write_reclaim_all(bands.foreign)
        };
        let enabled = bands.can_operate && !bands.busy && !bands.deciding && !bands.owed;
        // Handed back to the BIOS, or left with the other program where the
        // hand-back was refused (ADR-0272; found on 2026-11-20).
        let why = foreign_why(bands, words);
        let (height, press, _) = card(
            ui,
            id.with("foreign"),
            place(y),
            &Card {
                edge: palette.warn,
                glyph: true,
                heading: words.foreign_write(),
                said: &why,
                said_ink: palette.ink_dim,
                word: &word,
                enabled,
                second: None,
                locked: (!bands.can_operate).then(|| words.needs_operate_reclaim()),
                then: None,
            },
            palette,
            state,
        );
        if press {
            pressed = Some(Pressed::Reclaim);
        }
        // A status region named by its heading: said as it appears,
        // its button read inside it.
        access::region(
            ui,
            id.with("foreign said"),
            Rect::from_min_size(pos2(column.min.x, y), vec2(column.width(), height)),
            access::Tone::Status,
            &format!("{}. {why}", words.foreign_write()),
        );
        y += height + look::GAP;
    }
    for chip in bands.asked {
        let (height, press) = chip_band(
            ui,
            id.with(("consent", &chip.prefix)),
            place(y),
            (chip, bands),
            palette,
            words,
            state,
        );
        if press.is_some() {
            pressed = press;
        }
        y += height + look::GAP;
    }
    for output in bands.outputs {
        let (height, press) = output_band(
            ui,
            id.with(("consent output", &output.control)),
            place(y),
            (output, bands),
            palette,
            words,
            state,
        );
        if press.is_some() {
            pressed = press;
        }
        y += height + look::GAP;
    }
    if let Some(trouble) = bands.trouble {
        // An alert: said as it appears - the banner of the bad edge
        // is that region itself (`banner`).
        let (height, _) = banner(
            ui,
            id.with("trouble"),
            place(y),
            palette.bad,
            trouble,
            None,
            palette,
            &mut state.focus,
        );
        y += height + look::GAP;
    }
    (y - top, pressed)
}

/// The question about a chip behind an EC window (ADR-0173); says how tall it
/// came out and what was pressed.
fn chip_band(
    ui: &Ui,
    id: Id,
    place: Rect,
    (chip, bands): (&Asked, &Bands<'_>),
    palette: &Palette,
    words: &dyn Words,
    state: &mut State,
) -> (f32, Option<Pressed>) {
    // What follows a yes; where the session may operate and not manage, with
    // the one prompt it takes (ADR-0262).
    let then = if bands.can_operate && !bands.can_manage {
        format!(
            "{} {}",
            words.consent_given_why(),
            words.needs_manage_consent()
        )
    } else {
        words.consent_given_why().to_owned()
    };
    let (height, press, _) = card(
        ui,
        id,
        place,
        &Card {
            edge: palette.accent,
            glyph: false,
            heading: &words.consent_chip(&chip.model),
            said: words.consent_question(),
            said_ink: palette.ink,
            word: words.consent_give(),
            enabled: bands.can_operate && !bands.busy && !bands.deciding,
            second: None,
            locked: (!bands.can_operate).then(|| words.needs_operate_consent()),
            then: Some(&then),
        },
        palette,
        state,
    );
    (height, press.then(|| Pressed::Give(chip.prefix.clone())))
}

/// The question about one output nothing can check beforehand (ADR-0252):
/// a band as a chip's, with "Schreiben nachweisen" beside its answer where
/// the chip has a fan output to prove; says how tall it came out and what
/// was pressed.
fn output_band(
    ui: &Ui,
    id: Id,
    place: Rect,
    (output, bands): (&AskedOutput, &Bands<'_>),
    palette: &Palette,
    words: &dyn Words,
    state: &mut State,
) -> (f32, Option<Pressed>) {
    // What follows a yes, with the one prompt it takes as a chip's does.
    let then = if bands.can_operate && !bands.can_manage {
        format!(
            "{} {}",
            words.output_consent_given_why(),
            words.needs_manage_consent()
        )
    } else {
        words.output_consent_given_why().to_owned()
    };
    let open = bands.can_operate && !bands.busy && !bands.deciding;
    let (height, press, prove) = card(
        ui,
        id,
        place,
        &Card {
            edge: palette.accent,
            glyph: false,
            heading: &words.consent_output(&output.name),
            said: &words.output_consent_question(output.pump),
            said_ink: palette.ink,
            word: words.consent_give(),
            enabled: open,
            // The way to a proof run: its dialog, as "Schreiben nachweisen"
            // opens it on that output's row.
            second: output
                .proof
                .as_ref()
                .map(|_| (words.prove(), open && !bands.bench_busy)),
            locked: (!bands.can_operate).then(|| words.needs_operate_consent()),
            then: Some(&then),
        },
        palette,
        state,
    );
    let pressed = match (press, prove, &output.proof) {
        (true, _, _) => Some(Pressed::GiveOutput {
            chip: output.chip.clone(),
            control: output.control.clone(),
        }),
        (false, true, Some(proof)) => Some(Pressed::Prove(proof.clone())),
        _ => None,
    };
    (height, pressed)
}

/// A band set down the page: the reclaim and the questions of consent.
struct Card<'a> {
    edge: egui::Color32,
    /// The warning's glyph before the heading.
    glyph: bool,
    heading: &'a str,
    said: &'a str,
    said_ink: egui::Color32,
    word: &'a str,
    enabled: bool,
    /// A second button beside the first, and whether it may be pressed: the
    /// way to a proof run beside the question about an output (ADR-0252).
    second: Option<(&'a str, bool)>,
    /// Why the buttons cannot be pressed, at a mark beside them.
    locked: Option<&'a str>,
    /// What follows a yes, quieter, under the button.
    then: Option<&'a str>,
}

/// Draws a band set down the page: the heading at `size::BODY` 600, the
/// sentence at `size::TEXT`, the button - and the second beside it, 8 px
/// on - on a line of its own 2 px lower, and what follows it; says how tall
/// it came out and whether each button was pressed.
#[expect(
    clippy::too_many_lines,
    reason = "the card's parts in the order they stand"
)]
fn card(
    ui: &Ui,
    id: Id,
    place: Rect,
    card: &Card<'_>,
    palette: &Palette,
    state: &mut State,
) -> (f32, bool, bool) {
    let painter = ui.painter().clone();
    let left = place.min.x + 3.0 + PAD_X;
    let room = place.max.x - 1.0 - PAD_X - left;
    let gap = look::SPACE[2];
    let body = line_height(size::BODY);
    let glyph = if card.glyph {
        size::BODY + look::SPACE[2]
    } else {
        0.0
    };
    // The window's h2: spaced capitals in `ink_dim`, at the body's size.
    let heading = wrapped(
        &painter,
        &card.heading.to_uppercase(),
        Face::Semibold,
        size::BODY,
        palette.ink_dim,
        room - glyph,
        0.08 * size::BODY,
    );
    let text_line = line_height(size::TEXT);
    let said = wrapped(
        &painter,
        card.said,
        Face::Body,
        size::TEXT,
        card.said_ink,
        room,
        0.0,
    );
    let note_line = line_height(size::NOTE);
    let then = card
        .then
        .map(|then| {
            wrapped(
                &painter,
                then,
                Face::Body,
                size::NOTE,
                palette.ink_dim,
                room,
                0.0,
            )
        })
        .unwrap_or_default();
    let button = act_size(ui, card.word);
    #[expect(clippy::cast_precision_loss, reason = "a few lines")]
    let content = body * heading.len().max(1) as f32
        + gap
        + text_line * said.len() as f32
        + gap
        + look::SPACE[0]
        + button.y
        + if then.is_empty() {
            0.0
        } else {
            gap + note_line * then.len() as f32
        };
    let height = content + 2.0 * (PAD_Y + 1.0);
    frame(
        ui,
        Rect::from_min_size(place.min, vec2(place.width(), height)),
        card.edge,
        palette,
    );
    let mut y = place.min.y + 1.0 + PAD_Y;
    if card.glyph {
        icons::paint(
            ui,
            Icon::Warning,
            Rect::from_min_size(
                pos2(left, y + (body - size::BODY) / 2.0),
                vec2(size::BODY, size::BODY),
            ),
            card.edge,
        );
    }
    for text in &heading {
        text.paint_in_line(&painter, pos2(left + glyph, y), body);
        y += body;
    }
    y += gap;
    for text in &said {
        text.paint_in_line(&painter, pos2(left, y), text_line);
        y += text_line;
    }
    y += gap + look::SPACE[0];
    let pressed = act(
        ui,
        id.with("act"),
        pos2(left, y),
        card.word,
        false,
        card.enabled,
        palette,
        state,
    );
    let mut end = left + button.x;
    let second = card.second.is_some_and(|(word, enabled)| {
        let x = end + look::SPACE[3];
        end = x + act_size(ui, word).x;
        act(
            ui,
            id.with("second"),
            pos2(x, y),
            word,
            false,
            enabled,
            palette,
            state,
        )
    });
    if let Some(locked) = card.locked {
        let mark = explain::glyph(size::BODY);
        explain::show_end(
            ui,
            id.with("why not"),
            pos2(end + look::SPACE[3], y + (button.y - mark) / 2.0),
            size::BODY,
            &explain::Says::about(&*state.speech, locked, card.word),
            palette,
            &mut state.focus,
        );
    }
    y += button.y;
    if !then.is_empty() {
        y += gap;
        for text in &then {
            text.paint_in_line(&painter, pos2(left, y), note_line);
            y += note_line;
        }
    }
    (height, pressed, second)
}

/// The chips the description marks as waiting for consent, in its order.
pub(super) fn asked_of(chips: &[hwcockpit_ipc::ChipInfo]) -> Vec<Asked> {
    chips
        .iter()
        .filter(|chip| chip.consent.as_deref() == Some("awaiting"))
        .map(|chip| Asked {
            prefix: chip.prefix.clone(),
            model: chip.model.clone(),
        })
        .collect()
}

/// The outputs the status lists as waiting for a consent of their own
/// (ADR-0252), in its order, each with its chip from the description - one
/// whose chip or whose row is not known yet is not asked about - and the
/// first fan output of that chip a proof run can be started on: writable,
/// still marked unproven, not a pump, with a speed sensor paired or offered,
/// and not waiting for a consent itself.
pub(super) fn outputs_of(
    lists: &Lists,
    controls: &[ControlInfo],
    chips: &[hwcockpit_ipc::ChipInfo],
    known: &Known<'_>,
) -> Vec<AskedOutput> {
    lists
        .uncheckable
        .iter()
        .filter_map(|id| {
            let control = controls.iter().find(|each| &each.id == id)?;
            let chip = chips
                .iter()
                .find(|chip| id.starts_with(&format!("{}/", chip.prefix)))?;
            let of_the_chip = format!("{}/", chip.prefix);
            let proof = controls
                .iter()
                .find(|each| {
                    each.id.starts_with(&of_the_chip)
                        && each.writable
                        && each.writing.as_deref() == Some("unproven")
                        && !lists.uncheckable.contains(&each.id)
                        && !known.role(&each.id).is_some_and(FanRole::is_pump)
                        && tachometer_of(each, known).is_some()
                })
                .map(|each| each.id.clone());
            Some(AskedOutput {
                control: id.clone(),
                chip: chip.prefix.clone(),
                name: known.display_name(control),
                pump: known.role(id).is_some_and(FanRole::is_pump),
                proof,
            })
        })
        .collect()
}

/// The lists a row reads, out of the status and the description.
pub(super) fn lists_of(status: Option<&hwcockpit_ipc::SystemStatus>, asked: &[Asked]) -> Lists {
    Lists {
        unchecked: status.map_or_else(Vec::new, |status| status.unchecked.clone()),
        uncheckable: status.map_or_else(Vec::new, |status| status.uncheckable.clone()),
        awaiting: status.map_or_else(Vec::new, |status| status.awaiting_consent.clone()),
        asking: asked.iter().map(|chip| chip.prefix.clone()).collect(),
        unproven: status.map_or_else(Vec::new, |status| status.unproven.clone()),
        frozen: status.map_or_else(Vec::new, |status| status.frozen.clone()),
    }
}

#[cfg(test)]
mod tests {
    //! What the band over another program's outputs says.

    use super::*;
    use crate::words::Speech;
    use crate::words::locale::Locale;

    fn speech(language: &str) -> Speech {
        Speech::new(Locale::restore(Some(language), None, "de-DE"))
    }

    /// The bands with `foreign` outputs another program writes to, `left` of
    /// them left with it.
    fn bands(foreign: usize, left: usize) -> Bands<'static> {
        Bands {
            released: false,
            foreign,
            unreturned: left,
            can_operate: true,
            can_manage: true,
            busy: false,
            deciding: false,
            owed: false,
            asked: &[],
            outputs: &[],
            bench_busy: false,
            trouble: None,
        }
    }

    /// Found on 2026-11-20: the band claims a hand-back to the BIOS only
    /// where it happened - for outputs left with the other program, their
    /// hand-back refused (`foreign_unreturned`, ADR-0272), it says that
    /// program alone drives them, in the words of the control page's reason
    /// where every one is so, and how many where some are -, in both
    /// languages. It used to say "ans BIOS zurückgegeben" of all.
    #[test]
    fn the_band_claims_no_hand_back_to_the_bios_that_did_not_happen() {
        let board = "lpc/nct6798d/control/2";
        let german = speech("de");
        assert_eq!(
            foreign_why(&bands(2, 0), &*german),
            german.foreign_write_why()
        );
        let all = foreign_why(&bands(1, 1), &*german);
        assert_eq!(
            Some(all.clone()),
            german.reason_why("foreign_unreturned", None, board)
        );
        assert!(
            all.starts_with("HardwareCockpit konnte diesen Ausgang nicht ans BIOS zurückgeben")
        );
        assert_eq!(
            foreign_why(&bands(3, 1), &*german),
            "Ein anderes Programm schreibt auf diese Ausgänge. HardwareCockpit hat sie ans BIOS zurückgegeben, wo das ging, und regelt keinen von ihnen mehr – einer davon ließ sich nicht zurückgeben, den steuert das andere Programm allein. Die Notfallregel greift für keinen von ihnen."
        );
        assert!(foreign_why(&bands(3, 2), &*german).contains(
            "– 2 davon ließen sich nicht zurückgeben, die steuert das andere Programm allein."
        ));

        let english = speech("en");
        assert_eq!(
            foreign_why(&bands(2, 0), &*english),
            english.foreign_write_why()
        );
        assert_eq!(
            Some(foreign_why(&bands(2, 2), &*english)),
            english.reason_why("foreign_unreturned", None, board)
        );
        assert_eq!(
            foreign_why(&bands(3, 1), &*english),
            "Another program is writing to these outputs. HardwareCockpit has handed them back to the BIOS where it could and controls none of them any more – one of them could not be handed back, and the other program alone controls it. The emergency rule covers none of them."
        );
        assert!(foreign_why(&bands(3, 2), &*english).contains(
            "– 2 of them could not be handed back, and the other program alone controls those."
        ));
    }
}
