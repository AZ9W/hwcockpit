// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The outputs, each with what belongs to the output itself (ADR-0193): the page "Ausgänge".
//!
//! Every region is a module beside this one, in the order they stand: the
//! row at the head with "Alles ans BIOS" (`head.rs`); the bands - released,
//! another program, the question before a chip behind an EC window is taken
//! over, the question before an output nothing can check beforehand is,
//! a request refused (`bands.rs`); the picture (`flow.rs`); and the
//! outputs as rows of one card (`cards.rs`), with what opens under a row
//! (`output_card.rs`): its hour (`hour.rs`), its name and role
//! (`naming.rs`), the bench (`identify.rs`, `calibrate.rs`) and its
//! behaviour (`behaviour.rs`). The reckoning is `crate::outputs` and
//! `crate::owed`.
//!
//! **What stayed here is what reads state and what calls the service**: the
//! layout, the frame, the stored configuration, the running profile, what
//! has been sent and what may be taken back - and the presses that send.
//! Every request goes through the bridge's desk (`requests.rs`):
//!
//! - **A change of an output's behaviour** (ADR-0108) is stored so: the
//!   configuration read (`config.get`), the
//!   change applied to it, stored on that revision (`config.put`), once more
//!   on a `conflict`; and then asked about with the window's question
//!   (`crate::dialogs::apply`) where a fan can be heard doing it,
//!   or said by a receipt where it cannot. "Zurücknehmen"
//!   puts back what stood, with the warnings accepted (ADR-0147). A change
//!   that brings a warning is refused in the warning's words (ADR-0146).
//!   A minimum, or the stop threshold of a measurement taken over, that
//!   lowers the floor of a pump or of a fan that may not stand still takes
//!   the right to manage (ADR-0251): a session without it hands that one
//!   field to the command line run elevated, one prompt, and the rest of
//!   the change follows as above (ADR-0263); a declined prompt
//!   leaves the field as stored and says so.
//! - **A name and a role** are stored the same way, with no question
//!   after them; a refusal stands under the form.
//! - **Outputs another program has taken** are asked back at once
//!   (`controls.reclaim`, ADR-0065); the button stays shut until the frame
//!   stops calling them foreign.
//! - **A chip's first takeover** is agreed to (`controls.consent`, ADR-0173);
//!   what the answer changed arrives as from any other window. A new consent
//!   takes the right to manage: a session without it hands it to the command
//!   line's `consent` run elevated, one prompt (ADR-0262), and a declined
//!   prompt leaves the chip waiting and says so.
//! - **The takeover of one output nothing can check beforehand** - a pump,
//!   or one without a speed signal, on a chip no proof has passed on here -
//!   is agreed to the same way, with the output beside its chip
//!   (`controls.consent` with `control`, ADR-0252), and "Schreiben
//!   nachweisen" beside the answer opens the proof run's dialog on a fan
//!   output of that chip with a speed signal, the other way out.
//! - **Every output handed to the BIOS, or taken back** (ADR-0037),
//!   through the window's one handover (`crate::handover`): neither asks
//!   first, as from the overview, the palette and the tray (ADR-0244), and a
//!   hand-over is said by a receipt with "Regelung wieder aufnehmen" on it.
//! - **An identification** is the window's one run (`crate::identify`).
//! - **A calibration and a proof run** are opened here and run in the
//!   window's dialogs (`dialogs/calibration.rs`, `dialogs/proof.rs`).
//!
//! Which row is open is the page's address (`open`, ADR-0163), as
//! the palette and the curve editor open it.
//!
//! To a screen reader (`shell/access.rs`) the rows' buttons say whether they
//! are open, the bands are said as they appear, and the naming's refusal is
//! an alert.

#![expect(
    clippy::indexing_slicing,
    reason = "indexes from before the lint; replaced by `get` and iterators when this file is next worked on"
)]
mod bands;
mod behaviour;
mod calibrate;
mod cards;
mod flow;
mod head;
pub(crate) mod hour;
mod identify;
pub(crate) mod naming;
mod output_card;
mod pieces;
#[cfg(test)]
#[cfg(feature = "mock")]
mod pressed;

/// The page's width rule and its dashed edge, which an empty profile on the
/// curve editor lays out and draws by as well.
pub(crate) use self::flow::{ABREAST_FROM, dashed_box};

use hwcockpit_ipc::methods::{self, Nothing};
use std::collections::BTreeSet;

use egui::{Id, Rect, Ui};
use hwcockpit_config::{Config, CurveDef, FanRole, Issue};
use hwcockpit_ipc::{ConfigResult, ControlInfo, ControlsReclaimed, Right};

use self::cards::{Cards, Did, Row};
use self::hour::{Traces, hours_of, rows_of, traces_of, unturned};
use self::naming::Draft;
use self::output_card::Asked;
use crate::bridge::{Failure, FailureCode};
use crate::charts::history::Taken;
use crate::charts::output::spark_of;
use crate::components::panel;
use crate::dialogs::apply::{self, Answer as DialogAnswer, Question};
use crate::look::{self, Palette, size};
use crate::model::Model;
use crate::outputs::{
    Facts, ParamPatch, Tuned, curving_of, display_name, floor_lowered_by, foreign_of, held_of,
    links_of, patches_of, running_profile, sources_of, standing_patch, state_of, still_owed,
    tuned_in_force, unused_of, with_identity, with_patches,
};
use crate::owed::{Known, tachometer_of};
use crate::pages::overview::held::Reading;
use crate::requests::{Answer, Reply, Requests};
use crate::shell::State;
use crate::shell::route::Page;
use crate::shell::toasts::ToastKind;
use crate::words::Words;

/// A change that has been stored and waits to be kept or undone, with the
/// question that names it (`Undo`).
#[derive(Debug, Clone, PartialEq)]
struct Undo {
    heading: String,
    body: String,
    control: String,
    /// What stood before, put back by "Zurücknehmen".
    back: Vec<ParamPatch>,
}

/// A change of the stored configuration this page sends.
#[derive(Debug, Clone, PartialEq)]
enum Change {
    /// A change of an output's behaviour, and whether a fan is heard doing
    /// it (`effective`), whether everything was with the BIOS, and what the
    /// output is called.
    Tune {
        control: String,
        change: Tuned,
        effective: bool,
        handed: bool,
        name: String,
    },
    /// A name and a role.
    Identity {
        control: String,
        name: String,
        role: Option<FanRole>,
    },
    /// What stood before a change, put back with its warnings accepted
    /// (ADR-0147).
    Back {
        control: String,
        patches: Vec<ParamPatch>,
    },
}

/// A change on its way: read, then stored, once more on a conflict.
#[derive(Debug, Clone, PartialEq)]
struct Writing {
    number: u64,
    change: Change,
    /// Whether it was sent once already and met a conflict.
    again: bool,
    /// What stood for the changed parameters in the document it was applied
    /// to, for the way back - or, where `before_kept`, in the one read before
    /// the command line lowered a floor of it (ADR-0263).
    before: Vec<ParamPatch>,
    before_kept: bool,
}

/// The field of a change that lowers a floor, on its way through the command
/// line run elevated (ADR-0263): by the number of the errand,
/// the whole change, and what stood before it for the way back.
#[derive(Debug, Clone, PartialEq)]
struct Elevating {
    number: u64,
    change: Change,
    before: Vec<ParamPatch>,
}

/// What the page keeps from frame to frame.
#[derive(Debug, Default)]
pub(crate) struct Control {
    /// What "Zurücknehmen" would undo, while the question is asked.
    undo: Option<Undo>,
    /// Whether a call of this page is on its way.
    busy: bool,
    /// Why the last request did not go through.
    trouble: Option<String>,
    /// The outputs a take-back was asked for (`asked`).
    asked: Vec<String>,
    /// The change on its way, and the number the next one gets.
    writing: Option<Writing>,
    written: u64,
    /// The field of a change that lowers a floor, with the command line run
    /// elevated (ADR-0263).
    elevating: Option<Elevating>,
    /// The form of a name and a role, while it is open.
    naming: Option<Draft>,
    /// The output whose row the palette asked to bring into view.
    seek: Option<String>,
}

impl Control {
    /// Brings an output's row into view once the page stands.
    pub(crate) fn seek(&mut self, control: &str) {
        self.seek = Some(control.to_owned());
    }

    /// Whether this answer is one of the page's.
    pub(crate) fn asks(reply: Reply) -> bool {
        matches!(
            reply,
            Reply::ControlRead(_)
                | Reply::ControlStored(_)
                | Reply::FloorTuned(_)
                | Reply::Reclaimed
                | Reply::ConsentGiven
                | Reply::ConsentElevated
                | Reply::OutputConsentGiven
                | Reply::OutputConsentElevated
                | Reply::IdentifyStarted
                | Reply::IdentifyCancelled
        )
    }

    /// Starts a change of the stored configuration (`stored.write`): the
    /// configuration is read first, and the change applied to what comes.
    fn write(&mut self, change: Change, requests: &mut Requests) {
        self.write_with(change, None, requests);
    }

    /// The same, with what stood before already known where `before` says
    /// it - read before the command line changed a field of it.
    fn write_with(
        &mut self,
        change: Change,
        before: Option<Vec<ParamPatch>>,
        requests: &mut Requests,
    ) {
        self.written += 1;
        self.writing = Some(Writing {
            number: self.written,
            change,
            again: false,
            before_kept: before.is_some(),
            before: before.unwrap_or_default(),
        });
        requests.ask::<methods::ConfigGet>(&Nothing {}, Reply::ControlRead(self.written));
    }

    /// Starts a change of an output's behaviour whose `field` lowers a floor
    /// a session without the right to manage may not (ADR-0251): that field
    /// through the command line run elevated, `floor <control> <field>`, one
    /// prompt (ADR-0263), with what stood in `stored` kept for
    /// the way back.
    fn elevate(
        &mut self,
        change: Change,
        field: hwcockpit_config::FloorChange,
        stored: &Config,
        requests: &mut Requests,
    ) {
        let Change::Tune {
            control,
            change: tuned,
            ..
        } = &change
        else {
            return;
        };
        let before = patches_of(tuned)
            .iter()
            .map(|patch| standing_patch(stored, control, patch.key))
            .collect();
        self.written += 1;
        requests.run(
            crate::requests::Errand::Floor {
                control: control.clone(),
                change: field,
            },
            Reply::FloorTuned(self.written),
        );
        self.elevating = Some(Elevating {
            number: self.written,
            change,
            before,
        });
    }

    /// Takes the service's answer to one of the page's questions.
    pub(crate) fn answered(
        &mut self,
        reply: Reply,
        answer: &Answer,
        requests: &mut Requests,
        toasts: &mut crate::shell::toasts::Toasts,
        now: f64,
        words: &dyn Words,
    ) {
        match reply {
            Reply::ControlRead(number) => self.read(number, answer, requests, words),
            Reply::ControlStored(number) => {
                self.stored(number, answer, requests, toasts, now, words);
            }
            Reply::FloorTuned(number) => {
                self.elevated(number, answer, requests, toasts, now, words);
            }
            Reply::Reclaimed => {
                self.busy = false;
                match answer {
                    Ok(value) => {
                        if let Ok(reclaimed) =
                            serde_json::from_value::<ControlsReclaimed>(value.clone())
                        {
                            self.asked = reclaimed.reclaimed;
                        }
                    }
                    Err(failure) => {
                        self.trouble = Some(words.save_problem(&failure.code.to_string()));
                    }
                }
            }
            Reply::ConsentGiven => {
                self.busy = false;
                if let Err(failure) = answer {
                    // `needs_manage` for a refusal for the right to manage,
                    // where the window took the session for one that has it
                    // (ADR-0262).
                    self.trouble = Some(words.consent_refusal(&failure.said()));
                }
            }
            // Given through the command line run elevated (ADR-0262): what it
            // changed arrives as from any other client.
            Reply::ConsentElevated => {
                self.busy = false;
                if let Err(failure) = answer {
                    self.trouble = Some(words.consent_elevated_refusal(&failure.said()));
                }
            }
            // The same for one output nothing can check beforehand
            // (ADR-0252), said of the output.
            Reply::OutputConsentGiven => {
                self.busy = false;
                if let Err(failure) = answer {
                    self.trouble = Some(words.output_consent_refusal(&failure.said()));
                }
            }
            Reply::OutputConsentElevated => {
                self.busy = false;
                if let Err(failure) = answer {
                    self.trouble = Some(words.output_consent_elevated_refusal(&failure.said()));
                }
            }
            _ => {}
        }
    }

    /// The configuration read for a change: the change applied to it and
    /// stored on its revision.
    fn read(&mut self, number: u64, answer: &Answer, requests: &mut Requests, words: &dyn Words) {
        let Some(writing) = self
            .writing
            .as_mut()
            .filter(|writing| writing.number == number)
        else {
            return;
        };
        let current = match answer {
            Ok(value) => serde_json::from_value::<ConfigResult>(value.clone())
                .map_err(|error| Failure::logged(FailureCode::ProtocolError, &error)),
            Err(failure) => Err(failure.clone()),
        };
        let current = match current {
            Ok(current) => current,
            Err(failure) => {
                self.failed(&failure, words);
                return;
            }
        };
        let (next, accept) = match &writing.change {
            Change::Tune {
                control, change, ..
            } => {
                let patches = patches_of(change);
                if !writing.before_kept {
                    writing.before = patches
                        .iter()
                        .map(|patch| standing_patch(&current.config, control, patch.key))
                        .collect();
                }
                (with_patches(&current.config, control, &patches), false)
            }
            Change::Identity {
                control,
                name,
                role,
            } => (with_identity(&current.config, control, name, *role), false),
            Change::Back { control, patches } => {
                (with_patches(&current.config, control, patches), true)
            }
        };
        // The way back alone accepts the warnings of what it puts back; a
        // change is sent without, and is refused where it brings one.
        requests.ask::<methods::ConfigPutStored>(
            &hwcockpit_ipc::ConfigPut {
                base_revision: current.revision,
                config: next,
                accept_warnings: accept,
            },
            Reply::ControlStored(number),
        );
    }

    /// A change stored, or refused; once more on a conflict.
    fn stored(
        &mut self,
        number: u64,
        answer: &Answer,
        requests: &mut Requests,
        toasts: &mut crate::shell::toasts::Toasts,
        now: f64,
        words: &dyn Words,
    ) {
        let Some(writing) = self
            .writing
            .clone()
            .filter(|writing| writing.number == number)
        else {
            return;
        };
        match answer {
            Err(failure) if failure.code == FailureCode::Conflict && !writing.again => {
                self.writing = Some(Writing {
                    again: true,
                    ..writing
                });
                requests.ask::<methods::ConfigGet>(&Nothing {}, Reply::ControlRead(number));
            }
            Err(failure) => self.failed(&failure.clone(), words),
            Ok(_) => {
                self.writing = None;
                match writing.change {
                    tune @ Change::Tune { .. } => {
                        self.tuned(tune, writing.before, toasts, now, words);
                    }
                    Change::Identity { .. } => self.naming = None,
                    Change::Back { .. } => {}
                }
            }
        }
    }

    /// A change of an output's behaviour that went through: asked about
    /// where a fan can be heard doing it, said by a receipt where it cannot
    /// (ADR-0038), with `back` for "Zurücknehmen".
    fn tuned(
        &mut self,
        change: Change,
        back: Vec<ParamPatch>,
        toasts: &mut crate::shell::toasts::Toasts,
        now: f64,
        words: &dyn Words,
    ) {
        let Change::Tune {
            control,
            change,
            effective,
            handed,
            name,
        } = change
        else {
            return;
        };
        self.busy = false;
        if effective {
            self.undo = Some(Undo {
                heading: words.tuned_heading(&name, &change),
                body: words.tuned_body(&change),
                control,
                back,
            });
        } else {
            toasts.show(
                ToastKind::Ok,
                &words.tuned_not_in_force(handed),
                Some(&words.tuned_said(&name, &change)),
                now,
            );
        }
    }

    /// What came of the field the command line was run elevated for
    /// (ADR-0263). Done: a minimum is the whole change, and
    /// went through as one stored here would; a measurement taken over has
    /// its start to follow, stored as every change here is, with what stood
    /// before the command line for the way back. Refused or declined: the
    /// field stays as stored, and the band says why.
    fn elevated(
        &mut self,
        number: u64,
        answer: &Answer,
        requests: &mut Requests,
        toasts: &mut crate::shell::toasts::Toasts,
        now: f64,
        words: &dyn Words,
    ) {
        let Some(elevating) = self
            .elevating
            .take_if(|elevating| elevating.number == number)
        else {
            return;
        };
        match answer {
            Err(failure) => {
                self.busy = false;
                self.trouble = Some(words.floor_refusal(&failure.said(), ""));
            }
            Ok(_) => match &elevating.change {
                Change::Tune {
                    change: Tuned::Measured { .. },
                    ..
                } => self.write_with(elevating.change, Some(elevating.before), requests),
                _ => self.tuned(elevating.change, elevating.before, toasts, now, words),
            },
        }
    }

    /// Why a change did not go through, where it is said.
    fn failed(&mut self, failure: &Failure, words: &dyn Words) {
        let Some(writing) = self.writing.take() else {
            return;
        };
        match writing.change {
            Change::Tune { .. } => {
                self.busy = false;
                self.trouble = Some(refused(failure, words));
            }
            Change::Identity { .. } => {
                if let Some(draft) = &mut self.naming {
                    draft.saving = false;
                    draft.problem = Some(refused(failure, words));
                }
            }
            Change::Back { .. } => self.trouble = Some(words.revert_failed().to_owned()),
        }
    }
}

#[cfg(test)]
#[cfg(feature = "mock")]
impl Control {
    /// What the change on its way would put back by "Zurücknehmen", for the
    /// tests of `pressed`, which need the made-up service: nothing where
    /// none is on its way.
    pub(crate) fn writing_before(&self) -> Vec<ParamPatch> {
        self.writing
            .as_ref()
            .map(|writing| writing.before.clone())
            .unwrap_or_default()
    }
}

/// Why a store of this page's own did not go through, as a sentence
/// (`refused`): with the warnings it brings, which nothing here may confirm,
/// in the window's language.
fn refused(failure: &Failure, words: &dyn Words) -> String {
    let issues: Vec<Issue> = crate::curves::editor::issues_of(failure);
    words.store_refusal(
        &failure.said(),
        &crate::words::issues::warnings_said(&issues, words.locale()),
    )
}

/// Draws the page in its column, from its top - under the title the frame
/// drew; says how tall it came out.
pub(crate) fn show(ui: &Ui, column: Rect, model: &Model, state: &mut State) -> f32 {
    let mut control = std::mem::take(&mut state.control);
    let height = page(ui, column, model, &mut control, state);
    state.control = control;
    height
}

#[expect(
    clippy::too_many_lines,
    reason = "the page's regions in the order they stand"
)]
fn page(ui: &Ui, column: Rect, model: &Model, control: &mut Control, state: &mut State) -> f32 {
    let speech = state.speech;
    let words: &dyn Words = &*speech;
    let base = state.palette();
    let id = Id::NULL.with("control page");
    let heading = (size::GAUGE * 1.25 * 64.0).floor() / 64.0;
    let top = column.min.y + heading + look::GAP;
    let connected = model.connected;
    let can_operate = connected
        && model
            .connection
            .as_ref()
            .is_some_and(|connection| connection.rights.contains(&Right::Operate));
    let can_manage = connected
        && model
            .connection
            .as_ref()
            .is_some_and(|connection| connection.rights.contains(&Right::Manage));
    let controls: &[ControlInfo] = model.layout.as_ref().map_or(&[], |layout| &layout.controls);
    let stored: Option<&Config> = model
        .profiles
        .as_ref()
        .and_then(|profiles| profiles.stored.as_ref())
        .map(|stored| &stored.0.config);
    let profile = stored.and_then(running_profile);
    let curves: Vec<CurveDef> = profile.map_or_else(Vec::new, |profile| {
        stored
            .map(|config| {
                config
                    .curves
                    .iter()
                    .filter(|curve| curve.profile() == profile.id)
                    .cloned()
                    .collect()
            })
            .unwrap_or_default()
    });
    let scoped: Option<Config> = stored.map(|config| Config {
        curves: curves.clone(),
        ..config.clone()
    });
    let assignments = profile
        .map(|profile| profile.assignments.clone())
        .unwrap_or_default();
    let status = model.status.as_ref();
    let released = status.and_then(|status| status.holding.as_deref()) == Some("released");
    let offers_handing = !crate::processor::nothing_to_control(status);
    let asked_chips = bands::asked_of(model.info.as_ref().map_or(&[], |info| &info.chips));
    let lists = bands::lists_of(status, &asked_chips);

    let read = Reading {
        sensors: &model.sensors,
        now: &model.now,
        qualities: &model.qualities,
        controls: model.controls.as_deref(),
    };
    let name = |each: &ControlInfo| display_name(stored, each);
    let known = Known {
        config: stored,
        name: &name,
    };
    let foreign: BTreeSet<String> = foreign_of(controls, &read)
        .iter()
        .map(|each| each.id.clone())
        .collect();
    // Of those, the ones left with the other program (ADR-0272), for the
    // band's words.
    let unreturned = controls
        .iter()
        .enumerate()
        .filter(|(at, _)| read.why_of(*at) == Some("foreign_unreturned"))
        .count();
    let still = still_owed(&control.asked, &foreign);
    if still.len() != control.asked.len() {
        control.asked = still;
    }
    let owed = !control.asked.is_empty();
    let occupied = control.busy || state.handover.busy;
    let deciding = control.undo.is_some();
    let settable = can_operate && !occupied && !deciding;
    let asked_outputs = bands::outputs_of(
        &lists,
        controls,
        model.info.as_ref().map_or(&[], |info| &info.chips),
        &known,
    );
    let bench_busy = model
        .calibration
        .as_ref()
        .is_some_and(|run| run.state == hwcockpit_ipc::CalibrationState::Running)
        || model
            .proof
            .as_ref()
            .is_some_and(|run| run.state == hwcockpit_ipc::ProofState::Running);

    // Without a connection the readings are the last that came: the page
    // dims.
    let palette = if connected {
        base
    } else {
        Palette {
            ink: base.ink_dim,
            ..base
        }
    };
    let mut y = top;
    if offers_handing {
        let (height, pressed) = head::show(
            ui,
            id.with("head"),
            column,
            y,
            &head::Head {
                released,
                can_operate,
                busy: occupied,
                deciding,
            },
            &palette,
            words,
            state,
        );
        if pressed == Some(head::Pressed::Resume) && can_operate && !occupied {
            state.handover.resume(&mut state.requests);
        }
        // "Alles ans BIOS" asks nobody either (`handover.release`,
        // ADR-0244).
        if pressed == Some(head::Pressed::Release) && can_operate && !occupied {
            state.handover.release(&mut state.requests);
        }
        y += height + look::GAP;
    }
    let (height, pressed) = bands::show(
        ui,
        id.with("bands"),
        column,
        y,
        &bands::Bands {
            released,
            foreign: foreign.len(),
            unreturned,
            can_operate,
            can_manage,
            busy: occupied,
            deciding,
            owed,
            asked: &asked_chips,
            outputs: &asked_outputs,
            bench_busy: bench_busy || state.identifications.busy(),
            trouble: control.trouble.as_deref(),
        },
        &palette,
        words,
        state,
    );
    y += height;
    match pressed {
        Some(bands::Pressed::Reclaim)
            if can_operate && !occupied && !deciding && !owed && !foreign.is_empty() =>
        {
            control.busy = true;
            control.trouble = None;
            let taking: Vec<&String> = foreign.iter().collect();
            state.requests.ask::<methods::ControlsReclaim>(
                &hwcockpit_ipc::ControlReclaim {
                    controls: taking.into_iter().cloned().collect(),
                },
                Reply::Reclaimed,
            );
        }
        // A new consent takes the right to manage (ADR-0262): without it,
        // the command line's `consent` run elevated, one prompt. The band
        // asks only for chips that wait, so every consent asked here is a new
        // one.
        Some(bands::Pressed::Give(prefix)) if can_operate && !occupied && !deciding => {
            control.busy = true;
            control.trouble = None;
            if can_manage {
                state.requests.ask::<methods::ControlsConsent>(
                    &hwcockpit_ipc::ConsentGive::new(prefix),
                    Reply::ConsentGiven,
                );
            } else {
                state.requests.run(
                    crate::requests::Errand::Consent {
                        chip: prefix,
                        control: None,
                    },
                    Reply::ConsentElevated,
                );
            }
        }
        // One output nothing can check beforehand (ADR-0252): the same
        // right, the same way without it. The band asks only for
        // outputs that wait, so every consent asked here is a new one.
        Some(bands::Pressed::GiveOutput {
            chip,
            control: output,
        }) if can_operate && !occupied && !deciding => {
            control.busy = true;
            control.trouble = None;
            if can_manage {
                state.requests.ask::<methods::ControlsConsent>(
                    &hwcockpit_ipc::ConsentGive::output(chip, output),
                    Reply::OutputConsentGiven,
                );
            } else {
                state.requests.run(
                    crate::requests::Errand::Consent {
                        chip,
                        control: Some(output),
                    },
                    Reply::OutputConsentElevated,
                );
            }
        }
        // The other way out: the proof run's dialog on a fan output of the
        // chip, which starts the run as from that output's row.
        Some(bands::Pressed::Prove(output)) if can_operate && !occupied && !deciding => {
            state.proofs.show(&output);
        }
        _ => {}
    }

    if stored.is_none() || (!connected && model.layout.is_none()) {
        // Nothing has been read yet, or nobody can be read.
        let said = if model.connection.is_some() && !connected {
            words.no_layout_offline()
        } else {
            words.loading()
        };
        let height = panel::sentence(ui, column, y, said, &palette);
        return y + height - column.min.y;
    }

    // The picture.
    let curving = curving_of(controls, &read);
    let links = links_of(
        scoped.as_ref(),
        controls,
        &assignments,
        profile.is_some() && !released,
        &curving,
    );
    let sources = sources_of(scoped.as_ref(), &model.sensors);
    let held = held_of(profile, controls, words);
    let now_ms = model.clock.now_ms();
    y += flow::show(
        ui,
        id.with("flow"),
        column,
        y,
        &flow::Flow {
            sources: &sources,
            curves: &curves,
            controls,
            assignments: &assignments,
            held: &held,
            unused: unused_of(&curves, &assignments),
            links: &links,
            read: &read,
            known: &known,
            chip: model
                .info
                .as_ref()
                .is_some_and(|info| !info.chips.is_empty()),
            now_ms,
            usb: model.info.as_ref().map_or(&[], |info| &info.usb),
        },
        &palette,
        words,
        state,
    );

    // The rows, in their order, one of them open where the address says.
    let traces: Vec<Traces> = controls
        .iter()
        .map(|each| traces_of(each, &model.sensors, tachometer_of(each, &known)))
        .collect();
    // Each sensor's hour read in place, not copied for every output up to
    // three times a frame; the rows' small
    // hours drawn over the span chosen at the label over them (ADR-0293),
    // whether a fan turned still read over the hour.
    let history = crate::charts::spans::kept_of(model);
    let span = state
        .spans
        .shown(crate::charts::spans::key::CONTROL_SMALL, history);
    if !controls.is_empty() {
        y += crate::components::span_label::small_row(
            ui,
            id.with("small"),
            crate::charts::spans::key::CONTROL_SMALL,
            column.min.x,
            column.width(),
            0.0,
            y,
            history,
            &palette,
            state,
            words,
        );
    }
    let kept = |sensor: &str| model.record.readings(sensor).spanned(span);
    let ordered = rows_of(controls, &|_, at| {
        unturned(&traces[at], read.why_of(at), &kept, &|sensor| {
            read.now(sensor)
        })
    });
    let opened = state
        .route
        .param(Page::Control, "open")
        .filter(|open| controls.iter().any(|each| &each.id == open));
    let facts = Facts {
        assignments: &assignments,
        curves: &curves,
        controls,
        settable,
        read: &read,
        known: &known,
        running: profile.map(|profile| profile.name.as_str()),
        lists: &lists,
    };
    let rows: Vec<Row<'_>> = ordered
        .iter()
        .map(|row| {
            let traces = &traces[row.at];
            Row {
                control: row.control,
                output: state_of(row.control, row.at, &facts, words),
                quiet: row.quiet,
                open: opened.as_deref() == Some(row.control.id.as_str()),
                spark: spark_of(
                    traces
                        .duty
                        .as_ref()
                        .map(|id| Taken::of(kept(id)))
                        .as_ref()
                        .map(Taken::hour),
                    traces
                        .speed
                        .as_ref()
                        .map(|id| Taken::of(kept(id)))
                        .as_ref()
                        .map(Taken::hour),
                ),
            }
        })
        .collect();
    let hours = opened.as_ref().and_then(|open| {
        controls
            .iter()
            .position(|each| &each.id == open)
            .map(|at| hours_of(&traces[at], &kept, words))
    });
    let identifications = std::mem::take(&mut state.identifications);
    let bench = calibrate::Bench {
        can_operate,
        calibration: model.calibration.as_ref(),
        proof: model.proof.as_ref(),
        identifications: &identifications,
    };
    let sensor_name = |sensor: &str| read.sensor_name(sensor);
    let seek = control.seek.take();
    let (height, did) = cards::show(
        ui,
        id.with("cards"),
        column,
        y + look::GAP,
        &rows,
        &Cards {
            bench: &bench,
            known: &known,
            sensor_name: &sensor_name,
            hours: hours.as_ref(),
            seek: seek.as_deref(),
            now_ms,
            usb: model.info.as_ref().map_or(&[], |info| &info.usb),
        },
        &mut control.naming,
        &palette,
        words,
        state,
    );
    state.identifications = identifications;
    if height > 0.0 {
        y += look::GAP + height;
    }
    for did in did {
        match did {
            Did::Toggle(output) => {
                let open = if opened.as_deref() == Some(output.as_str()) {
                    ""
                } else {
                    output.as_str()
                };
                state.keep(Page::Control, &[("open", open)]);
            }
            Did::Opened(output, asked) => {
                let Some(each) = controls.iter().find(|each| each.id == output) else {
                    continue;
                };
                match asked {
                    Asked::Naming => {
                        control.naming = match control.naming.take() {
                            Some(form) if form.control == output => None,
                            _ => {
                                let entry = stored.and_then(|config| config.controls.get(&output));
                                Some(Draft::of(each, &display_name(stored, each), entry))
                            }
                        };
                    }
                    Asked::Named(naming::Asked::Close) => control.naming = None,
                    Asked::Named(naming::Asked::Save(name, role)) => {
                        if !can_operate {
                            if let Some(form) = &mut control.naming {
                                form.problem = Some(words.needs_operate_identity().to_owned());
                            }
                        } else if control.writing.is_none() {
                            if let Some(form) = &mut control.naming {
                                form.saving = true;
                                form.problem = None;
                            }
                            control.write(
                                Change::Identity {
                                    control: output,
                                    name,
                                    role,
                                },
                                &mut state.requests,
                            );
                        }
                    }
                    Asked::ShowCurve(curve) => {
                        state.curve_editor.show_in(&curve);
                        let _ = state.go(Page::Curves);
                    }
                    Asked::Curves => {
                        let _ = state.go(Page::Curves);
                    }
                    Asked::Tune(change) => {
                        if settable && control.writing.is_none() && control.elevating.is_none() {
                            control.busy = true;
                            control.trouble = None;
                            let name = display_name(stored, each);
                            // A floor lowered takes the right to manage
                            // (ADR-0251); without it, that field goes to the
                            // command line run elevated (ADR-0263). With it -
                            // a window started as administrator by hand -
                            // stored here as every change.
                            let field = stored
                                .filter(|_| !can_manage)
                                .and_then(|config| floor_lowered_by(config, &output, &change));
                            let tune = Change::Tune {
                                control: output,
                                change,
                                effective: tuned_in_force(stored, &each.id, released),
                                handed: released,
                                name,
                            };
                            match (field, stored) {
                                (Some(field), Some(config)) => {
                                    control.elevate(tune, field, config, &mut state.requests);
                                }
                                _ => control.write(tune, &mut state.requests),
                            }
                        }
                    }
                    Asked::Identify(identify::Pressed::Begin(of)) => {
                        state
                            .identifications
                            .begin(&of, bench_busy, &mut state.requests);
                    }
                    Asked::Identify(identify::Pressed::Stop) => {
                        state.identifications.cancel(&mut state.requests);
                    }
                }
            }
        }
    }

    // A changed behaviour is applied and then asked about (ADR-0038).
    if let Some(undo) = &control.undo {
        let question = Question {
            heading: &undo.heading,
            body: &undo.body,
            confirm: words.keep(),
            cancel: words.take_back(),
        };
        match apply::show(ui, id.with("apply"), &question, &base, state) {
            Some(DialogAnswer::Keep) => control.undo = None,
            Some(DialogAnswer::Revert) => {
                if let Some(undo) = control.undo.take() {
                    control.write(
                        Change::Back {
                            control: undo.control,
                            patches: undo.back,
                        },
                        &mut state.requests,
                    );
                }
            }
            None => {}
        }
    }
    y - column.min.y
}

#[cfg(test)]
mod tests {
    //! The page's logic: what a change sends and how its answers are taken.

    use super::*;
    use crate::requests::Requests;
    use crate::words::Speech;
    use crate::words::locale::Locale;
    use serde_json::json;

    fn speech() -> Speech {
        Speech::new(Locale::restore(Some("de"), None, "de-DE"))
    }

    fn stored() -> serde_json::Value {
        let mut config = serde_json::to_value(Config::default()).expect("a document");
        config["active_profile"] = json!("quiet");
        config["profiles"] = json!([{ "id": "quiet", "name": "Leise", "assignments": {
            "fan/0": { "mode": "curve", "curve": "cpu" } } }]);
        config["controls"] = json!({ "fan/0": { "params": { "step_down": 10 } } });
        json!({ "revision": 7, "config": config })
    }

    /// A fall stored through the configuration with its revision, asked
    /// about; "Zurücknehmen" puts back what stood with the warnings
    /// accepted.
    #[test]
    fn a_change_of_behaviour_is_stored_asked_about_and_taken_back() {
        let speech = speech();
        let mut control = Control::default();
        let mut requests = Requests::default();
        let mut toasts = crate::shell::toasts::Toasts::default();
        control.write(
            Change::Tune {
                control: "fan/0".into(),
                change: Tuned::Fall(Some(20.0)),
                effective: true,
                handed: false,
                name: "CPU-Lüfter".into(),
            },
            &mut requests,
        );
        let asked = requests.take();
        assert_eq!(asked[0].method, "config.get");
        control.answered(
            asked[0].reply,
            &Ok(stored()),
            &mut requests,
            &mut toasts,
            1.0,
            &*speech,
        );
        let put = requests.take();
        assert_eq!(put[0].method, "config.put");
        assert_eq!(put[0].params["base_revision"], 7);
        assert!(put[0].params.get("accept_warnings").is_none());
        assert_eq!(
            put[0].params["config"]["controls"]["fan/0"]["params"]["step_down"],
            5.0
        );
        // Somebody stored in between: read once more and applied again.
        control.answered(
            put[0].reply,
            &Err(Failure::with(
                FailureCode::Conflict,
                json!({ "current_revision": 8 }),
            )),
            &mut requests,
            &mut toasts,
            1.0,
            &*speech,
        );
        let again = requests.take();
        assert_eq!(again[0].method, "config.get");
        control.answered(
            again[0].reply,
            &Ok(stored()),
            &mut requests,
            &mut toasts,
            1.0,
            &*speech,
        );
        let put = requests.take();
        control.answered(
            put[0].reply,
            &Ok(json!({ "revision": 9 })),
            &mut requests,
            &mut toasts,
            1.0,
            &*speech,
        );
        let undo = control.undo.clone().expect("asked about");
        assert_eq!(undo.heading, "CPU-Lüfter: Abfall in 20 s – behalten?");
        assert!(!control.busy);
        // Taken back: what stood, with the warnings accepted.
        control.undo = None;
        control.write(
            Change::Back {
                control: undo.control,
                patches: undo.back,
            },
            &mut requests,
        );
        let read = requests.take();
        control.answered(
            read[0].reply,
            &Ok(stored()),
            &mut requests,
            &mut toasts,
            1.0,
            &*speech,
        );
        let back = requests.take();
        assert_eq!(back[0].params["accept_warnings"], true);
        assert_eq!(
            back[0].params["config"]["controls"]["fan/0"]["params"]["step_down"],
            10.0
        );
    }

    /// A take-back that meets a conflict is applied
    /// once more to what somebody else stored, and accepts there too; a
    /// change sent again after a conflict does not accept on its second try
    /// either; and a second conflict in a row is given up on and said.
    #[test]
    fn a_conflict_is_met_once_more_and_given_up_at_the_second() {
        let speech = speech();
        let mut requests = Requests::default();
        let mut toasts = crate::shell::toasts::Toasts::default();
        let conflict = || {
            Err(Failure::with(
                FailureCode::Conflict,
                json!({ "current_revision": 8 }),
            ))
        };
        let answer = |control: &mut Control,
                      requests: &mut Requests,
                      toasts: &mut crate::shell::toasts::Toasts,
                      answer: &Answer| {
            let asked = requests.take();
            control.answered(asked[0].reply, answer, requests, toasts, 1.0, &*speech);
            asked
        };
        for (change, accepts) in [
            (
                Change::Back {
                    control: "fan/0".into(),
                    patches: vec![],
                },
                true,
            ),
            (
                Change::Tune {
                    control: "fan/0".into(),
                    change: Tuned::Fall(Some(20.0)),
                    effective: true,
                    handed: false,
                    name: "CPU-Lüfter".into(),
                },
                false,
            ),
        ] {
            let mut control = Control::default();
            control.write(change, &mut requests);
            answer(&mut control, &mut requests, &mut toasts, &Ok(stored()));
            let first = answer(&mut control, &mut requests, &mut toasts, &conflict());
            assert_eq!(first[0].method, "config.put");
            assert_eq!(first[0].params.get("accept_warnings").is_some(), accepts);
            // Read again, and sent on top of what somebody else stored.
            let read = answer(&mut control, &mut requests, &mut toasts, &Ok(stored()));
            assert_eq!(read[0].method, "config.get");
            let again = requests.take();
            assert_eq!(again[0].method, "config.put");
            assert_eq!(again[0].params.get("accept_warnings").is_some(), accepts);
            // A second conflict in a row: given up, and nothing more asked.
            control.answered(
                again[0].reply,
                &conflict(),
                &mut requests,
                &mut toasts,
                1.0,
                &*speech,
            );
            assert_eq!(requests.take().len(), 0);
            assert!(control.trouble.is_some() || toasts.failures().next().is_some());
            assert!(!control.busy);
        }
    }

    /// A change that brings a warning is refused in the warning's words; one
    /// not heard is said by a receipt.
    #[test]
    fn a_refusal_is_said_and_an_unheard_change_receipted() {
        let speech = speech();
        let mut control = Control::default();
        let mut requests = Requests::default();
        let mut toasts = crate::shell::toasts::Toasts::default();
        let tune = |effective| Change::Tune {
            control: "fan/0".into(),
            change: Tuned::Minimum(5.0),
            effective,
            handed: false,
            name: "CPU-Lüfter".into(),
        };
        control.write(tune(true), &mut requests);
        let read = requests.take();
        control.answered(
            read[0].reply,
            &Ok(stored()),
            &mut requests,
            &mut toasts,
            1.0,
            &*speech,
        );
        let put = requests.take();
        control.answered(
            put[0].reply,
            &Err(Failure::with(
                FailureCode::NeedsConfirmation,
                json!({ "issues": [{ "level": "warn", "code": "curve_too_low_hot", "path": "curves[0]",
                                     "message": "too timid in the heat" }] }),
            )),
            &mut requests,
            &mut toasts,
            1.0,
            &*speech,
        );
        assert_eq!(
            control.trouble.as_deref(),
            Some(
                "Der Dienst warnt vor dieser Änderung: too timid in the heat. Hier lässt sie sich nicht bestätigen."
            )
        );
        assert!(control.undo.is_none());
        control.write(tune(false), &mut requests);
        let read = requests.take();
        control.answered(
            read[0].reply,
            &Ok(stored()),
            &mut requests,
            &mut toasts,
            1.0,
            &*speech,
        );
        let put = requests.take();
        control.answered(
            put[0].reply,
            &Ok(json!({ "revision": 8 })),
            &mut requests,
            &mut toasts,
            1.0,
            &*speech,
        );
        assert!(control.undo.is_none());
        assert_eq!(toasts.receipts().count(), 1);
    }

    /// The real page against the made-up service at 1240 by 2200, driven
    /// through egui's own input.
    #[cfg(feature = "mock")]
    struct Window {
        ctx: egui::Context,
        model: Model,
        state: State,
        time: f64,
    }

    #[cfg(feature = "mock")]
    impl Window {
        fn open() -> Self {
            let speech = speech();
            let model = crate::mock::model_at(
                "2026-10-12T07:06:00Z",
                5,
                100,
                crate::mock::address::Address::PLAIN,
                &*speech,
            )
            .unwrap_or_else(|| panic!("the made-up service answers"));
            let mut state = State::from_preferences(&crate::preferences::Preferences {
                last_page: Some("#/rules/outputs".to_owned()),
                ..crate::preferences::Preferences::default()
            });
            state.speech = speech;
            let ctx = egui::Context::default();
            look::apply(&ctx, true);
            let mut page = Self {
                ctx,
                model,
                state,
                time: 1.0,
            };
            page.frame(Vec::new());
            page.frame(Vec::new());
            // The window's list of programs is read as it opens, wherever
            // it stands (`consents.rs`): not this page's question.
            let _ = page.state.take_requests();
            page
        }

        fn frame(&mut self, events: Vec<egui::Event>) {
            let input = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(1240.0, 2200.0),
                )),
                time: Some(self.time),
                events,
                ..egui::RawInput::default()
            };
            self.time += 0.1;
            let (model, state) = (&self.model, &mut self.state);
            let mut output = self.ctx.run_ui(input, |ui| {
                crate::app::content(ui, model, state, crate::shell::Window::default());
            });
            output.textures_delta.clear();
        }

        fn press(&mut self, x: f32, y: f32) {
            use egui::{Event, Modifiers, PointerButton, Pos2};
            let at = Pos2::new(x, y);
            let button = |pressed| Event::PointerButton {
                pos: at,
                button: PointerButton::Primary,
                pressed,
                modifiers: Modifiers::NONE,
            };
            self.frame(vec![Event::PointerMoved(at)]);
            self.frame(vec![button(true)]);
            self.frame(vec![button(false)]);
            self.frame(Vec::new());
        }

        /// Answers what the page asked with the stored configuration the
        /// made-up service has, and says what it asked next.
        fn answer_read(&mut self) -> Vec<crate::requests::Request> {
            let asked = self.state.take_requests();
            assert_eq!(asked[0].method, "config.get", "{asked:?}");
            let stored = self
                .model
                .profiles
                .as_ref()
                .and_then(|profiles| profiles.stored.as_ref())
                .map(|stored| serde_json::to_value(&*stored.0).expect("a document"))
                .expect("stored");
            self.state.answered(asked[0].reply, &Ok(stored));
            self.state.take_requests()
        }
    }

    /// The outputs as rows, and an output's name and role on its card: a
    /// press on a line opens its row and puts
    /// it in the address; "Name und Rolle", a name typed and Enter store it
    /// through the configuration on its revision. At 1240 px the first line
    /// stands from 1060.02, 44 high; "Name und
    /// Rolle" at 1068.19 by 1115.02.
    #[cfg(feature = "mock")]
    #[test]
    fn a_row_is_opened_and_an_output_named_through_the_page() {
        let mut page = Window::open();
        assert_eq!(page.state.route.param(Page::Control, "open"), None);
        page.press(300.0, 1082.0);
        assert_eq!(
            page.state.route.param(Page::Control, "open").as_deref(),
            Some("lpc/nct6779d/control/0")
        );
        page.press(1078.0, 1127.0);
        // The form starts from the name given, in the field that took the
        // keyboard; all of it chosen and typed over.
        assert_eq!(
            page.state
                .control
                .naming
                .as_ref()
                .map(|form| form.name.as_str()),
            Some("CPU-Lüfter")
        );
        page.frame(vec![egui::Event::Key {
            key: egui::Key::A,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::COMMAND,
        }]);
        page.frame(vec![egui::Event::Text("Prozessor".to_owned())]);
        page.frame(vec![egui::Event::Key {
            key: egui::Key::Enter,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        }]);
        page.frame(Vec::new());
        let put = page.answer_read();
        assert_eq!(put[0].method, "config.put");
        assert_eq!(
            put[0].params["config"]["controls"]["lpc/nct6779d/control/0"]["name"],
            "Prozessor"
        );
        // A press on the opened line closes it again.
        page.press(300.0, 1082.0);
        assert_eq!(page.state.route.param(Page::Control, "open"), None);
    }

    /// An output's behaviour on its card: a fall switched on in its select is
    /// stored as ten seconds for the full range, per cent a second in the
    /// file. The select at 333 by 1672.91, 81 by 26, its second name a row
    /// lower under it.
    #[cfg(feature = "mock")]
    #[test]
    fn a_fall_is_switched_on_through_the_page() {
        let mut page = Window::open();
        page.press(300.0, 1082.0);
        page.press(370.0, 1686.0);
        page.press(370.0, 1733.0);
        let put = page.answer_read();
        assert_eq!(put[0].method, "config.put");
        assert_eq!(
            put[0].params["config"]["controls"]["lpc/nct6779d/control/0"]["params"]["step_down"],
            10.0
        );
    }

    /// A name and a role are stored with no question, and the form closes;
    /// the other calls go out as the service names them.
    #[test]
    fn a_name_is_stored_and_the_page_s_calls_go_out() {
        let speech = speech();
        let mut control = Control::default();
        let mut requests = Requests::default();
        let mut toasts = crate::shell::toasts::Toasts::default();
        let fan: ControlInfo = serde_json::from_value(json!({
            "id": "fan/0", "name": "Fan 1", "min_duty": 0.0, "supports_zero": true,
            "stopping_needs_release": false, "writable": true
        }))
        .expect("a control");
        control.naming = Some(Draft::of(&fan, "Fan 1", None));
        control.write(
            Change::Identity {
                control: "fan/0".into(),
                name: "CPU-Lüfter".into(),
                role: Some(FanRole::Cpu),
            },
            &mut requests,
        );
        let read = requests.take();
        control.answered(
            read[0].reply,
            &Ok(stored()),
            &mut requests,
            &mut toasts,
            1.0,
            &*speech,
        );
        let put = requests.take();
        assert_eq!(
            put[0].params["config"]["controls"]["fan/0"]["name"],
            "CPU-Lüfter"
        );
        assert_eq!(put[0].params["config"]["controls"]["fan/0"]["role"], "cpu");
        control.answered(
            put[0].reply,
            &Ok(json!({ "revision": 8 })),
            &mut requests,
            &mut toasts,
            1.0,
            &*speech,
        );
        assert!(control.naming.is_none() && control.undo.is_none());
        control.answered(
            Reply::Reclaimed,
            &Ok(json!({ "reclaimed": ["fan/0"] })),
            &mut requests,
            &mut toasts,
            1.0,
            &*speech,
        );
        assert_eq!(control.asked, ["fan/0"]);
        control.answered(
            Reply::ConsentGiven,
            &Err(Failure::of(FailureCode::NotFound)),
            &mut requests,
            &mut toasts,
            1.0,
            &*speech,
        );
        assert!(
            control
                .trouble
                .as_deref()
                .is_some_and(|said| said.contains("Chip"))
        );
    }
}
