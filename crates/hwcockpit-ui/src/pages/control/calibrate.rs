// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The ways into the bench's two dialogs on an output's row: "Kalibrieren"
//! (F-004) and "Schreiben nachweisen" (ADR-0173; ADR-0182; ADR-0188).
//!
//! Each a minor button with the reason it cannot be pressed at a mark beside it (ADR-0051);
//! while its own run is under way, whoever started it, what it does and "Ansehen" instead.
//! "Kalibrieren" carries the tag "kalibriert" of a fan that was measured, with what was found
//! behind it.
//!
//! A press opens the window's dialog of the output, and "Ansehen" the same
//! dialog while its run goes on (`dialogs/calibration.rs`,
//! `dialogs/proof.rs`): opening it is all a button here does.

use egui::{Id, Pos2, Ui, pos2};
use hwcockpit_config::FanRole;
use hwcockpit_ipc::{CalibrationState, ControlInfo, ProofState};

use crate::components::explain;
use crate::components::minor::Minor;
use crate::components::tag::Tag;
use crate::identify::Identifications;
use crate::look::{self, Palette, size};
use crate::outputs::calibration_of;
use crate::owed::Known;
use crate::shell::State;
use crate::shell::text::{Face, Text, line_height};
use crate::words::Words;

/// What the bench holds, as the window knows it: the calibration's, the
/// proof's and the identification's runs (`calibrations`, `proofs`,
/// `identifications`).
pub(super) struct Bench<'a> {
    pub(super) can_operate: bool,
    pub(super) calibration: Option<&'a hwcockpit_ipc::CalibrationProgress>,
    pub(super) proof: Option<&'a hwcockpit_ipc::ProofProgress>,
    pub(super) identifications: &'a Identifications,
}

impl Bench<'_> {
    /// Whether a calibration is under way, and of which output.
    pub(super) fn calibrating(&self) -> Option<&hwcockpit_ipc::CalibrationProgress> {
        self.calibration
            .filter(|run| run.state == CalibrationState::Running)
    }

    /// Whether a proof run is under way, and of which output.
    pub(super) fn proving(&self) -> Option<&hwcockpit_ipc::ProofProgress> {
        self.proof.filter(|run| run.state == ProofState::Running)
    }

    /// Whether anything holds the bench.
    pub(super) fn busy(&self) -> bool {
        self.calibrating().is_some() || self.proving().is_some() || self.identifications.busy()
    }
}

/// The gap between a button, its mark and what stands beside it: 6 px
/// between lines, 10 px beside.
pub(super) const GAP: f32 = look::SPACE[4];

/// Why "Kalibrieren" cannot be pressed, the first reason that holds in the
/// order - a pump, the chip's consent,
/// the device's proof, the right, another run, a proof -; nothing where it
/// can.
fn calibrate_hold<'a>(
    control: &ControlInfo,
    bench: &Bench<'_>,
    (consent, unproven): (bool, bool),
    known: &Known<'_>,
    words: &'a dyn Words,
) -> Option<&'a str> {
    if known.role(&control.id) == Some(FanRole::Pump) {
        Some(words.pump_not_measured())
    } else if consent {
        Some(words.consent_first())
    } else if unproven {
        Some(words.unproven_why())
    } else if !bench.can_operate {
        Some(words.needs_operate())
    } else if bench.calibrating().is_some() || bench.identifications.busy_elsewhere(&control.id) {
        Some(words.another_running())
    } else if bench.proving().is_some() {
        Some(words.proof_holds_bench())
    } else {
        None
    }
}

/// Why "Schreiben nachweisen" cannot be pressed, the first reason that
/// holds in this order - the chip's consent,
/// the right, a calibration or identification, another output's proof -;
/// nothing where it can.
fn prove_hold<'a>(
    control: &ControlInfo,
    bench: &Bench<'_>,
    consent: bool,
    words: &'a dyn Words,
) -> Option<&'a str> {
    if consent {
        Some(words.consent_first())
    } else if !bench.can_operate {
        Some(words.needs_operate_proof())
    } else if bench.calibrating().is_some() || bench.identifications.busy() {
        Some(words.another_running())
    } else if bench.proving().is_some_and(|run| run.control != control.id) {
        Some(words.proof_holds_bench())
    } else {
        None
    }
}

/// Draws "Kalibrieren" with its mark and its tag from `at`, its row
/// `Minor::height` tall; says how wide it came out.
#[expect(
    clippy::too_many_arguments,
    reason = "the output, what holds the bench and the frame's state"
)]
pub(super) fn calibrate(
    ui: &Ui,
    id: Id,
    at: Pos2,
    control: &ControlInfo,
    bench: &Bench<'_>,
    (consent, unproven): (bool, bool),
    known: &Known<'_>,
    palette: &Palette,
    words: &dyn Words,
    state: &mut State,
) -> f32 {
    let painter = ui.painter();
    let row = Minor::height();
    let mut x = at.x;
    let measured = bench.calibrating().filter(|run| run.control == control.id);
    if let Some(run) = measured {
        let said = run.duty.map_or_else(
            || words.calibration_running().to_owned(),
            |duty| {
                format!(
                    "{} · {duty:.0} {}",
                    words.calibration_running(),
                    words.si_percent()
                )
            },
        );
        let text = Text::new(painter, &said, Face::Body, size::NOTE, 0.0, palette.accent);
        text.paint_in_line(
            painter,
            pos2(x, at.y + (row - line_height(size::NOTE)) / 2.0),
            line_height(size::NOTE),
        );
        x += text.width() + GAP;
        let watch = Minor::new(painter, words.watch(), palette);
        if watch.show(ui, id.with("watch"), pos2(x, at.y), true, palette, state) {
            state.calibrations.show(&control.id);
        }
        x += watch.width();
    } else {
        let hold = calibrate_hold(control, bench, (consent, unproven), known, words);
        let button = Minor::new(painter, words.calibrate(), palette);
        // Opening the dialog is all this does; the dialog measures.
        if button.show(
            ui,
            id.with("calibrate"),
            pos2(x, at.y),
            hold.is_none(),
            palette,
            state,
        ) {
            state.calibrations.show(&control.id);
        }
        x += button.width();
        if let Some(hold) = hold {
            x += GAP;
            mark(
                ui,
                id.with("why not"),
                pos2(x, at.y),
                (hold, words.calibrate()),
                palette,
                state,
            );
            x += explain::glyph(size::BODY);
        }
    }
    if let Some(kept) = calibration_of(known.config, &control.id) {
        x += GAP;
        let tag = Tag::plain(painter, words.calibrated(), palette);
        let says = words.calibrated_why(
            f64::from(kept.start),
            f64::from(kept.stop),
            kept.rpm_min,
            kept.rpm_max,
        );
        tag.show(
            ui,
            id.with("calibrated"),
            pos2(x, at.y + (row - tag.height()) / 2.0),
            Some(&says),
            palette,
            state,
        );
        x += tag.width();
    }
    x - at.x
}

/// Draws "Schreiben nachweisen" with its mark from `at`; says how wide it
/// came out.
#[expect(
    clippy::too_many_arguments,
    reason = "the output, what holds the bench and the frame's state"
)]
pub(super) fn prove(
    ui: &Ui,
    id: Id,
    at: Pos2,
    control: &ControlInfo,
    bench: &Bench<'_>,
    consent: bool,
    palette: &Palette,
    words: &dyn Words,
    state: &mut State,
) -> f32 {
    let painter = ui.painter();
    let row = Minor::height();
    let mut x = at.x;
    if bench.proving().is_some_and(|run| run.control == control.id) {
        let text = Text::new(
            painter,
            words.proof_running(),
            Face::Body,
            size::NOTE,
            0.0,
            palette.accent,
        );
        text.paint_in_line(
            painter,
            pos2(x, at.y + (row - line_height(size::NOTE)) / 2.0),
            line_height(size::NOTE),
        );
        x += text.width() + GAP;
        let watch = Minor::new(painter, words.watch(), palette);
        if watch.show(ui, id.with("watch"), pos2(x, at.y), true, palette, state) {
            state.proofs.show(&control.id);
        }
        return x + watch.width() - at.x;
    }
    let hold = prove_hold(control, bench, consent, words);
    let button = Minor::new(painter, words.prove(), palette);
    // Opening the dialog is all this does; the dialog starts the run.
    if button.show(
        ui,
        id.with("prove"),
        pos2(x, at.y),
        hold.is_none(),
        palette,
        state,
    ) {
        state.proofs.show(&control.id);
    }
    x += button.width();
    if let Some(hold) = hold {
        x += GAP;
        mark(
            ui,
            id.with("why not"),
            pos2(x, at.y),
            (hold, words.prove()),
            palette,
            state,
        );
        x += explain::glyph(size::BODY);
    }
    x - at.x
}

/// The mark beside a locked button, in the middle of its row, named after
/// `topic` - the button's word.
pub(super) fn mark(
    ui: &Ui,
    id: Id,
    at: Pos2,
    (says, topic): (&str, &str),
    palette: &Palette,
    state: &mut State,
) {
    let glyph = explain::glyph(size::BODY);
    explain::show(
        ui,
        id,
        pos2(at.x, at.y + (Minor::height() - glyph) / 2.0),
        size::BODY,
        &explain::Says::about(&*state.speech, says, topic),
        palette,
        &mut state.focus,
    );
}

#[cfg(test)]
mod tests {
    //! "Schreiben nachweisen" at an output of
    //! an unproven chip, mounted alone as `showing` mounts it - drawn frame
    //! by frame on egui's own input, with the window's keyboard and tips
    //! round it and a screen reader asking (`parameters::mounted`). The run
    //! that holds the bench is the one the model heard of, as the page hands
    //! it in.

    use hwcockpit_ipc::{CalibrationProgress, ProofProgress};
    use serde_json::json;

    use super::*;
    use crate::curves::fixtures::a_control;
    use crate::pages::curve_editor::Ctx;
    use crate::pages::curve_editor::mounted::{Draw, Mounted, Panel};
    use crate::words::locale::Locale;

    const PWM: &str = "lpc/nct6779d/control/2";

    /// A run of another output of the chip under way.
    fn elsewhere<T: serde::de::DeserializeOwned>() -> T {
        serde_json::from_value(json!({ "control": "lpc/nct6779d/control/0", "state": "running" }))
            .expect("progress")
    }

    /// The button at `PWM`, with this right and this wait for consent, and
    /// what holds the bench (`shown`).
    fn shown(
        can_operate: bool,
        consent: bool,
        calibration: Option<CalibrationProgress>,
        proof: Option<ProofProgress>,
    ) -> Mounted<()> {
        let control = a_control(PWM, json!({ "writing": "unproven" }));
        let identifications = Identifications::default();
        let mut draw: Box<Draw<'static, ()>> = Box::new(
            move |ui: &Ui, ctx: &Ctx<'_>, state: &mut State, _: &mut Vec<()>| {
                let bench = Bench {
                    can_operate,
                    calibration: calibration.as_ref(),
                    proof: proof.as_ref(),
                    identifications: &identifications,
                };
                prove(
                    ui,
                    Id::NULL.with("prove"),
                    pos2(20.0, 20.0),
                    &control,
                    &bench,
                    consent,
                    ctx.palette,
                    ctx.words,
                    state,
                );
            },
        );
        let locale = Locale::restore(Some("de"), None, "de-DE");
        (Panel::open(locale, &mut draw), draw)
    }

    /// The sentence the open sheet says, its lines joined.
    fn sheet(panel: &Panel<()>) -> String {
        panel.texts().join(" ")
    }

    /// "opens the proof dialog of this output".
    #[test]
    fn opens_the_proof_dialog_of_this_output() {
        let (mut panel, mut draw) = shown(true, false, None, None);
        let prove = panel.speech().prove();
        assert!(!panel.control(prove).disabled);
        panel.press(prove, &mut draw);
        assert_eq!(panel.state.proofs.open.as_deref(), Some(PWM));
    }

    /// "is held %s, and says why": without the right to operate, while a
    /// calibration runs, while another output is proved - the button disabled,
    /// the sentence behind the mark beside it (ADR-0051).
    #[test]
    fn is_held_and_says_why() {
        let words = Locale::restore(Some("de"), None, "de-DE");
        let speech = crate::words::Speech::new(words);
        for (can_operate, calibration, proof, why) in [
            (false, None, None, speech.needs_operate_proof()),
            (true, Some(elsewhere()), None, speech.another_running()),
            (true, None, Some(elsewhere()), speech.proof_holds_bench()),
        ] {
            let (mut panel, mut draw) = shown(can_operate, false, calibration, proof);
            assert!(panel.control(speech.prove()).disabled, "{why}");
            assert!(!sheet(&panel).contains(why), "{why}");
            // Named after the button it stands beside (`topic={PROVE}`).
            panel.press(&speech.explanation_of(speech.prove()), &mut draw);
            assert!(sheet(&panel).contains(why), "{why}: {}", sheet(&panel));
        }
    }

    /// "is held while its chip waits for consent to the takeover, whatever the
    /// right (ADR-0173)": the reason before the right.
    #[test]
    fn is_held_while_its_chip_waits_for_consent_whatever_the_right() {
        let (mut panel, mut draw) = shown(false, true, None, None);
        let speech = panel.speech();
        assert!(panel.control(speech.prove()).disabled);
        panel.press(&speech.explanation_of(speech.prove()), &mut draw);
        assert!(sheet(&panel).contains(speech.consent_first()));
        assert!(!sheet(&panel).contains(speech.needs_operate_proof()));
    }

    /// "leads back to a run of this output while it goes on".
    #[test]
    fn leads_back_to_a_run_of_this_output_while_it_goes_on() {
        let run: ProofProgress =
            serde_json::from_value(json!({ "control": PWM, "state": "running", "part": "driven" }))
                .expect("progress");
        let (mut panel, mut draw) = shown(true, false, None, Some(run));
        let speech = panel.speech();
        assert!(
            panel
                .texts()
                .iter()
                .any(|text| text == speech.proof_running())
        );
        panel.press(speech.watch(), &mut draw);
        assert_eq!(panel.state.proofs.open.as_deref(), Some(PWM));
    }

    /// The order the holds are asked in, of both buttons: the consent
    /// before the right, a pump before everything for "Kalibrieren".
    #[test]
    fn the_holds_come_in_their_order() {
        let speech = crate::words::Speech::new(Locale::restore(Some("de"), None, "de-DE"));
        let control = a_control(PWM, json!({ "writing": "unproven" }));
        let identifications = Identifications::default();
        let bench = |can_operate| Bench {
            can_operate,
            calibration: None,
            proof: None,
            identifications: &identifications,
        };
        assert_eq!(prove_hold(&control, &bench(true), false, &*speech), None);
        assert_eq!(
            prove_hold(&control, &bench(false), true, &*speech),
            Some(speech.consent_first())
        );
        let pump = crate::curves::fixtures::a_config(json!({
            "controls": { PWM: { "role": "pump" } }
        }));
        let name = |control: &ControlInfo| control.id.clone();
        let known = Known {
            config: Some(&pump),
            name: &name,
        };
        assert_eq!(
            calibrate_hold(&control, &bench(false), (true, true), &known, &*speech),
            Some(speech.pump_not_measured())
        );
        let known = Known {
            config: None,
            name: &name,
        };
        assert_eq!(
            calibrate_hold(&control, &bench(false), (true, true), &known, &*speech),
            Some(speech.consent_first())
        );
        assert_eq!(
            calibrate_hold(&control, &bench(false), (false, true), &known, &*speech),
            Some(speech.unproven_why())
        );
        assert_eq!(
            calibrate_hold(&control, &bench(true), (false, false), &known, &*speech),
            None
        );
    }
}
