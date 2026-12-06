// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Measuring an output, and finding out which fan hangs on it.
//!
//! A calibration drives one output through a ramp and watches a tachometer; an
//! identification pulses one and asks which speed answered. Both take a lease
//! on the output and both are the reason `Desk` exists - the loop does the
//! driving, these only ask for it (F-004, F-055, ADR-0066). Cut out of
//! `ipc.rs` by ADR-0070.

use std::time::Instant;

use hwcockpit_engine::model::{ControlId, SensorId};
use hwcockpit_ipc::error_code as code;
use hwcockpit_ipc::{
    CalibrationCancelled, CalibrationStart, CalibrationStarted, Id, IdentifyCancelled,
    IdentifyStart, IdentifyStarted, ProofCancelled, ProofStart, ProofStarted, Response, Right,
    RpcError,
};
use serde_json::json;
use tracing::info;

use crate::calibrating::{self, Claim, Job, Kind, Probe, Trial};
use crate::proven::Board;
use crate::proving::Witness;

use crate::ipc::handlers::controls::{awaiting_consent, not_driven};
use crate::ipc::rights::{permitted, unauthorized};
use crate::ipc::{After, Call, Params, Service, Session, answered, to_value};

/// Answers the methods that put a job on the bench, or take one off: a
/// calibration (F-004) or an identification (ADR-0016).
pub(in crate::ipc) fn bench(
    service: &Service,
    session: &mut Session,
    request: &Call<'_>,
    id: Option<Id>,
) -> (Response, After) {
    match request.method.as_str() {
        "calibration.start" => (
            permitted(session, Right::Operate, id, |id| {
                calibrate(service, session, request.params, id)
            }),
            After::Continue,
        ),
        "calibration.cancel" => (
            permitted(session, Right::Operate, id, |id| cancelled(service, id)),
            After::Continue,
        ),
        "identify.start" => (
            permitted(session, Right::Operate, id, |id| {
                identified(service, session, request.params, id)
            }),
            After::Continue,
        ),
        "identify.cancel" => (
            permitted(session, Right::Operate, id, |id| {
                identification_cancelled(service, id)
            }),
            After::Continue,
        ),
        // `operate` at least; the first run of what it proves takes
        // `manage`, which `proved` asks for (ADR-0262).
        "proof.start" => (
            permitted(session, Right::Operate, id, |id| {
                proved(service, session, request.params, id)
            }),
            After::Continue,
        ),
        // Stopping a run stays with `operate`, whoever started it (ADR-0262):
        // it ends a write, it starts none.
        "proof.cancel" => (
            permitted(session, Right::Operate, id, |id| {
                proof_cancelled(service, id)
            }),
            After::Continue,
        ),
        _ => (
            Response::failed(
                id,
                RpcError::new(code::METHOD_NOT_FOUND, "method_not_found"),
            ),
            After::Continue,
        ),
    }
}

/// `released` where everything has been handed to the firmware on request
/// ("Alles ans BIOS", ADR-0037): until regulation resumes, nothing is written,
/// a calibration, an identification or a proof run no more than a curve.
/// Refused at the start rather than at the first write - on 2026-10-19 a proof
/// run on the test machine watched its output for ten seconds and then ended
/// `write_failed`, with no word of why.
fn released(service: &Service) -> Option<&'static str> {
    service.released.wanted().then_some("released")
}

/// `card` for an NVIDIA card's cooler (ADR-0188): it is neither calibrated
/// nor identified. The card regulates it itself, takes it no lower than its
/// own minimum - 41 % on the GTX 1650 - and cannot stop it, so a run down to
/// a standstill measures nothing; which fan it is, the card says itself.
/// Its proof run is the one measurement it takes.
fn a_card_s(service: &Service, control: &str) -> Option<&'static str> {
    service.facts.cards.of(control).map(|_| "card")
}

/// Why a control this machine has may not be calibrated, if it may not.
///
/// Unknown chips are only ever read (AGENTS.md, rule 2), and a calibration is
/// forty writes in a row. Without an emergency rule nothing is taken over
/// (ADR-0020) - and a calibration runs a fan down to a standstill, which is
/// exactly when the rule would have to step in. And a pump is never calibrated
/// (ADR-0019): standing still is the one thing a pump must not do. Refused in
/// the service rather than only in the interface, so no way in can do it - the
/// command line has no dialog to leave the button out of.
fn not_calibrated(
    writable: bool,
    unarmed: Option<&'static str>,
    entry: Option<&hwcockpit_config::ControlConfig>,
) -> Option<&'static str> {
    not_driven(writable, unarmed)
        .or_else(|| {
            entry
                .and_then(|entry| entry.role)
                .is_some_and(hwcockpit_config::FanRole::is_pump)
                .then_some("pump")
        })
        .or_else(|| {
            // And the header nobody has said anything about (ADR-0066). The
            // role protects the pump somebody named; this protects the one
            // nobody did, which is the case the finding is about - a mainboard
            // connector reports that it can output nought, and that is a fact
            // about the chip and not about what is plugged into it.
            //
            // A reason of its own and not "pump": the way out is a different
            // one. `pump` means change the role or leave it alone; this means
            // somebody has to say what hangs there.
            (entry.and_then(|entry| entry.pump_ruled_out) != Some(true))
                .then_some("pump_not_ruled_out")
        })
}

/// Answers `calibration.start` (F-004).
///
/// Everything that can be refused is refused here, before the loop sees the
/// request: a control this machine does not have, one this build may not
/// write, a pump, a tachometer that is not a speed sensor, and a second
/// calibration while one is running. What reaches the loop is something it
/// can do.
fn calibrate(service: &Service, session: &Session, params: Params<'_>, id: Option<Id>) -> Response {
    let asked: CalibrationStart = match crate::ipc::params_of(params) {
        Ok(asked) => asked,
        Err(refusal) => return Response::failed(id, refusal),
    };

    let layout = service.board.layout();
    let Some(control) = layout
        .controls
        .iter()
        .find(|control| control.id == asked.control)
    else {
        return Response::failed(
            id,
            RpcError::with_data(
                code::NOT_FOUND,
                "not_found",
                json!({ "control": asked.control }),
            ),
        );
    };
    let stored = service.settings.current();
    let entry = stored.controls.get(&asked.control);
    let reason = a_card_s(service, &asked.control)
        .or_else(|| not_calibrated(control.writable, service.facts.unarmed(), entry))
        .or_else(|| held_back(service, &asked.control));
    if let Some(reason) = reason {
        return Response::failed(
            id,
            RpcError::with_data(
                code::UNSUPPORTED,
                "unsupported",
                json!({ "control": asked.control, "reason": reason }),
            ),
        );
    }

    // The tachometer named in the request, or the one the control is paired
    // with (F-003). Guessing one would calibrate the fan against somebody
    // else's speed.
    let tachometer = asked
        .tachometer
        .clone()
        .or_else(|| entry.and_then(|entry| entry.paired_sensor.clone()));
    let Some(tachometer) = tachometer else {
        return Response::failed(
            id,
            RpcError::with_data(
                code::INVALID_PARAMS,
                "invalid_params",
                json!({ "missing": "tachometer" }),
            ),
        );
    };
    if !layout
        .sensors
        .iter()
        .any(|sensor| sensor.id == tachometer && sensor.kind == "speed")
    {
        return Response::failed(
            id,
            RpcError::with_data(
                code::NOT_FOUND,
                "not_found",
                json!({ "tachometer": tachometer }),
            ),
        );
    }

    let (Ok(control_id), Ok(sensor_id)) = (
        ControlId::new(asked.control.clone()),
        SensorId::new(tachometer.clone()),
    ) else {
        return Response::failed(id, RpcError::new(code::INVALID_PARAMS, "invalid_params"));
    };

    let run = calibrating::Run {
        control: control_id,
        tachometer: sensor_id,
        procedure: hwcockpit_engine::calibration::Settings::default(),
        session: session.id,
        by: session.user.clone(),
    };
    match service.calibrations.request(run, Instant::now()) {
        Claim::Taken => {
            info!(
                session = session.id,
                control = asked.control.as_str(),
                tachometer = tachometer.as_str(),
                "calibration asked for"
            );
            answered(
                id,
                to_value(&CalibrationStarted {
                    control: asked.control,
                    tachometer,
                }),
            )
        }
        Claim::Busy(running) => Response::failed(
            id,
            RpcError::with_data(
                code::BUSY,
                "busy",
                json!({ "calibrating": running.as_str() }),
            ),
        ),
    }
}

/// Answers `calibration.cancel`.
///
/// Any session with the right to operate may stop a calibration, not only the
/// one that started it: a second window that sees a fan ramping and wants it
/// to stop is a reason to stop it.
fn cancelled(service: &Service, id: Option<Id>) -> Response {
    let cancelled = service.calibrations.cancel(Kind::Calibration);
    answered(id, to_value(&CalibrationCancelled { cancelled }))
}

/// Answers `identify.start` (F-003, ADR-0016).
///
/// Checked like a calibration - a control of this machine that may be
/// written - and then put on the same bench, which runs one job at a time.
/// The answer says what will be done and what watched; how it went arrives as
/// `identify.progress`. Nothing is stored at the end: the answer is a
/// proposal for somebody to confirm.
fn identified(
    service: &Service,
    session: &Session,
    params: Params<'_>,
    id: Option<Id>,
) -> Response {
    let asked: IdentifyStart = match crate::ipc::params_of(params) {
        Ok(asked) => asked,
        Err(refusal) => return Response::failed(id, refusal),
    };

    let layout = service.board.layout();
    let Some(control) = layout
        .controls
        .iter()
        .find(|control| control.id == asked.control)
    else {
        return Response::failed(
            id,
            RpcError::with_data(
                code::NOT_FOUND,
                "not_found",
                json!({ "control": asked.control }),
            ),
        );
    };
    // Unknown chips are only ever read (AGENTS.md, rule 2), and without an
    // emergency rule nothing is taken over (ADR-0020).
    let reason = not_driven(control.writable, service.facts.unarmed())
        .or_else(|| a_card_s(service, &asked.control))
        .or_else(|| held_back(service, &asked.control));
    if let Some(reason) = reason {
        return Response::failed(
            id,
            RpcError::with_data(
                code::UNSUPPORTED,
                "unsupported",
                json!({ "control": asked.control, "reason": reason }),
            ),
        );
    }
    let watching: Vec<SensorId> = layout
        .sensors
        .iter()
        .filter(|sensor| sensor.kind == "speed")
        .filter_map(|sensor| SensorId::new(sensor.id.clone()).ok())
        .collect();
    if watching.is_empty() {
        return Response::failed(
            id,
            RpcError::with_data(
                code::UNSUPPORTED,
                "unsupported",
                json!({ "control": asked.control, "reason": "no_speed_sensor" }),
            ),
        );
    }
    let Ok(control_id) = ControlId::new(asked.control.clone()) else {
        return Response::failed(id, RpcError::new(code::INVALID_PARAMS, "invalid_params"));
    };

    // Never below what the fan needs to turn: its stored minimum, or the
    // start its calibration found (ADR-0016).
    let floor = service
        .settings
        .current()
        .controls
        .get(&asked.control)
        .map(|entry| {
            entry
                .calibration
                .as_ref()
                .map_or(entry.params.minimum, |calibration| {
                    calibration.start.max(entry.params.minimum)
                })
        });
    let settings = hwcockpit_engine::identify::Settings::default().with_floor(floor);
    let started = IdentifyStarted {
        control: asked.control.clone(),
        high: settings.high.percent(),
        low: settings.low.percent(),
        watching: watching
            .iter()
            .map(|sensor| sensor.as_str().to_owned())
            .collect(),
    };
    let probe = Probe {
        control: control_id,
        sensors: watching,
        settings,
        session: session.id,
    };
    match service
        .calibrations
        .request_job(Job::Identify(probe), Instant::now())
    {
        Claim::Taken => {
            info!(
                session = session.id,
                control = asked.control.as_str(),
                watching = started.watching.len(),
                "identification asked for"
            );
            answered(id, to_value(&started))
        }
        Claim::Busy(running) => Response::failed(
            id,
            RpcError::with_data(code::BUSY, "busy", json!({ "running": running.as_str() })),
        ),
    }
}

/// Answers `proof.start` (ADR-0173).
///
/// The first run of what it proves on this machine's model takes the right to
/// manage (ADR-0262): it writes an untried path for the first time, a risk
/// whoever manages the machine decides, as reading its embedded controller is
/// (ADR-0181). Asked after the shape of the request and before its contents, as
/// `config.put` asks it ([`proves_anew`]); a run of what is proven here already
/// stays with `operate`.
///
/// Refused here, before the loop sees it, as a calibration is: a control
/// this machine does not have, one this build may not write, one without a
/// speed sensor, one the profile drives - the run watches the board take it
/// back, and a curve would take it first -, one another program writes to,
/// and a pump that already runs high. What reaches the loop can be run.
fn proved(service: &Service, session: &Session, params: Params<'_>, id: Option<Id>) -> Response {
    let asked: ProofStart = match crate::ipc::params_of(params) {
        Ok(asked) => asked,
        Err(refusal) => return Response::failed(id, refusal),
    };
    if !session.may(Right::Manage) && proves_anew(service, &asked.control) {
        return unauthorized(id, Right::Manage);
    }
    let trial = match trial_of(service, session, &asked) {
        Ok(trial) => trial,
        Err(refusal) => return Response::failed(id, refusal),
    };
    let started = ProofStarted {
        control: asked.control,
        tachometer: trial.tachometer.as_str().to_owned(),
        duty: trial.duty.percent(),
    };
    match service
        .calibrations
        .request_job(Job::Prove(Box::new(trial)), Instant::now())
    {
        Claim::Taken => {
            info!(
                session = session.id,
                control = started.control.as_str(),
                tachometer = started.tachometer.as_str(),
                duty = started.duty,
                "proof run asked for"
            );
            answered(id, to_value(&started))
        }
        Claim::Busy(running) => Response::failed(
            id,
            RpcError::with_data(code::BUSY, "busy", json!({ "running": running.as_str() })),
        ),
    }
}

/// The run `asked` stands for, or why there is none.
fn trial_of(service: &Service, session: &Session, asked: &ProofStart) -> Result<Trial, RpcError> {
    let refused = |reason: &str| {
        RpcError::with_data(
            code::UNSUPPORTED,
            "unsupported",
            json!({ "control": asked.control, "reason": reason }),
        )
    };
    let layout = service.board.layout();
    let Some((place, control)) = layout
        .controls
        .iter()
        .enumerate()
        .find(|(_, control)| control.id == asked.control)
    else {
        return Err(RpcError::with_data(
            code::NOT_FOUND,
            "not_found",
            json!({ "control": asked.control }),
        ));
    };
    // An NVIDIA card's cooler of the newer interface waits for a proof on
    // its card's model, `writable: false` until then (ADR-0177, ADR-0188):
    // the proof run is the one writer it takes before. Proven, it is
    // writable, and proved again like a chip proven already.
    let card = service.facts.cards.of(&asked.control);
    if let Some(reason) = not_driven(control.writable || card.is_some(), service.facts.unarmed()) {
        return Err(refused(reason));
    }
    if awaiting_consent(service, &asked.control) {
        return Err(refused("no_consent"));
    }
    if let Some(reason) = released(service) {
        return Err(refused(reason));
    }
    let witness = witness_of(service, &asked.control).ok_or_else(|| refused("no_chip"))?;

    let stored = service.settings.current();
    let entry = stored.controls.get(&asked.control);
    // The one named, the one it is paired with, or the one the hardware
    // names for it (F-003): here the fan has to be measured by something,
    // and the hardware's own candidate is what a proof without a pairing
    // has.
    let tachometer = asked
        .tachometer
        .clone()
        .or_else(|| entry.and_then(|entry| entry.paired_sensor.clone()))
        .or_else(|| control.tachometer.clone())
        .ok_or_else(|| refused("no_speed_sensor"))?;
    if !layout
        .sensors
        .iter()
        .any(|sensor| sensor.id == tachometer && sensor.kind == "speed")
    {
        return Err(RpcError::with_data(
            code::NOT_FOUND,
            "not_found",
            json!({ "tachometer": tachometer }),
        ));
    }
    let (duty, standing) = match &card {
        Some(card) => card_duty(service, (&layout, place), card).map_err(refused)?,
        None => (
            duty_for(service, (&layout, place, &asked.control), entry).map_err(refused)?,
            None,
        ),
    };

    let (Ok(control), Ok(tachometer)) = (
        ControlId::new(asked.control.clone()),
        SensorId::new(tachometer),
    ) else {
        return Err(RpcError::new(code::INVALID_PARAMS, "invalid_params"));
    };
    Ok(Trial {
        control,
        tachometer,
        duty,
        standing,
        settings: hwcockpit_engine::proof::Settings::default(),
        session: session.id,
        witness,
    })
}

/// Why nothing measures on `control` now, where something keeps it: its chip
/// waits for consent (`no_consent`), it waits for a consent of its own
/// (`uncheckable`), its USB device for its proof run (`unproven`), or
/// everything is with the firmware on request (`released`).
///
/// For a calibration and an identification; the proof run asks the chip's
/// consent and the release itself ([`trial_of`]). An output that waits for a
/// consent of its own - a pump, or an output without a speed sensor, of a
/// chip of an unproven family with no proof on this board (ADR-0252), with a
/// curve in the profile or without (decided on 2026-11-21) - is neither
/// calibrated nor identified before somebody agreed to its takeover: both
/// write to an output nothing can check beforehand. A proof run on it stays
/// allowed, since a pass is the way out (decided on 2026-11-20).
fn held_back(service: &Service, control: &str) -> Option<&'static str> {
    awaiting_consent(service, control)
        .then_some("no_consent")
        .or_else(|| uncheckable(service, control))
        .or_else(|| unproven(service, control))
        .or_else(|| released(service))
}

/// `uncheckable` where `control` waits until somebody agrees to its takeover
/// (ADR-0252; `SystemStatus::uncheckable`, the list the consent itself is
/// given for - `output_consented` in
/// `crates/hwcockpitd/src/ipc/handlers/controls.rs` - and full speed on
/// request leaves out, `waiting_for_consent` in
/// `crates/hwcockpitd/src/control.rs`).
fn uncheckable(service: &Service, control: &str) -> Option<&'static str> {
    service
        .board
        .waits_for_consent(control)
        .then_some("uncheckable")
}

/// Whether a proof run on `control` would be the first of what it proves on
/// this machine's model (ADR-0262): a chip of an unproven family that no run
/// has passed on with this board, a USB device whose own run has not passed
/// here, an NVIDIA card whose model no run has passed on - what the layout
/// marks `writing: "unproven"` for (`marked` in `sensors.rs`), in the order
/// [`witness_of`] finds what a run proves. Not for a chip of a family proven
/// already, nor for an output of none of them, which the run refuses for itself
/// (`no_chip`); a run of those stays with `operate`.
fn proves_anew(service: &Service, control: &str) -> bool {
    let proven = &service.facts.proven;
    if let Some(card) = service.facts.cards.of(control) {
        return !proven.holds_device(&card.identity);
    }
    if let Some(chip) = service
        .facts
        .chips
        .iter()
        .find(|chip| control.starts_with(&format!("{}/", chip.prefix)))
    {
        return chip.writing.as_deref() == Some("unproven")
            && !proven.holds(&chip.prefix, &Board::of(service.facts.board.as_ref()));
    }
    service
        .facts
        .usb
        .written_of(control)
        .is_some_and(|device| !proven.holds_device(&device.identity))
}

/// What a proof run on `control` proves: a chip on a board, a USB device of a
/// written family (ADR-0182), whose own speed reading of the channel measures
/// the fan, or an NVIDIA card's model (ADR-0188), whose cooler's own fan
/// measures it. `None` for an output of none of them.
fn witness_of(service: &Service, control: &str) -> Option<Witness> {
    if let Some(card) = service.facts.cards.of(control) {
        return Some(Witness {
            model: card.name,
            prefix: card.prefix,
            // The template's word, as for a USB device: the newer coolers'
            // interface is laid out as the template has it, and no card has
            // been seen to answer it right yet.
            writing: "unproven".to_owned(),
            board: Board::default(),
            proven: service.facts.proven.clone(),
            logs: crate::proving::logs_folder(),
            device: Some(card.identity),
        });
    }
    if let Some(chip) = service
        .facts
        .chips
        .iter()
        .find(|chip| control.starts_with(&format!("{}/", chip.prefix)))
    {
        return Some(Witness {
            model: chip.model.clone(),
            prefix: chip.prefix.clone(),
            writing: chip.writing.clone().unwrap_or_default(),
            board: Board::of(service.facts.board.as_ref()),
            proven: service.facts.proven.clone(),
            logs: crate::proving::logs_folder(),
            device: None,
        });
    }
    let device = service.facts.usb.written_of(control)?;
    Some(Witness {
        model: device.title,
        prefix: device.prefix,
        writing: "unproven".to_owned(),
        board: Board::default(),
        proven: service.facts.proven.clone(),
        logs: crate::proving::logs_folder(),
        device: Some(device.identity),
    })
}

/// `unproven` where a control is the output of a USB device whose proof run has
/// not passed here (ADR-0182): it stays with its device until then, and only
/// the proof run writes to it - not a calibration, not an identification.
fn unproven(service: &Service, control: &str) -> Option<&'static str> {
    service
        .facts
        .usb
        .unproven(control, &service.facts.proven)
        .then_some("unproven")
}

/// Where the output is driven, from where it stands (`proof::target`,
/// decided on 2026-10-18) - or why it may not be: HardwareCockpit drives it, or
/// another program writes to it.
///
/// A header nobody has ruled out as a pump (ADR-0066) is treated as one: it
/// is only driven up.
fn duty_for(
    service: &Service,
    (layout, place, control): (&hwcockpit_ipc::Layout, usize, &str),
    entry: Option<&hwcockpit_config::ControlConfig>,
) -> Result<hwcockpit_engine::model::Duty, &'static str> {
    let frame = undriven(service, (layout, place))?;
    let duty_sensor = control.replacen("/control/", "/pwm/", 1);
    #[expect(
        clippy::cast_possible_truncation,
        reason = "a duty in per cent fits a float of either width"
    )]
    let standing = layout
        .sensors
        .iter()
        .position(|sensor| sensor.id == duty_sensor)
        .and_then(|index| frame.s.get(index).copied().flatten())
        .map(|percent| percent as f32);
    let pump = entry.is_none_or(|entry| {
        entry.role.is_some_and(hwcockpit_config::FanRole::is_pump)
            || entry.pump_ruled_out != Some(true)
    });
    let floor = entry.map(|entry| {
        entry
            .calibration
            .as_ref()
            .map_or(entry.params.minimum, |calibration| {
                calibration.start.max(entry.params.minimum)
            })
    });
    hwcockpit_engine::proof::target(standing, floor, pump).map_err(|refusal| match refusal {
        hwcockpit_engine::proof::Refusal::PumpRunsHigh => "pump_runs_high",
    })
}

/// The frame as it stands, where it says the output at `place` is neither
/// written by HardwareCockpit nor another program's - or why a proof run may not
/// start on it: `not_ready`, `driven`, `foreign`.
fn undriven(
    service: &Service,
    (layout, place): (&hwcockpit_ipc::Layout, usize),
) -> Result<hwcockpit_ipc::Frame, &'static str> {
    let (_, frame) = service.board.frame();
    if frame.layout != layout.layout {
        return Err("not_ready");
    }
    match frame.c.get(place) {
        Some((Some(_), _)) => Err("driven"),
        // Handed back after the other program's write or not (ADR-0272):
        // another program writes to it either way.
        Some((None, reason))
            if reason == "foreign" || reason == crate::control::FOREIGN_UNRETURNED =>
        {
            Err("foreign")
        }
        _ => Ok(frame),
    }
}

/// Where an NVIDIA card's cooler is driven, and from where (ADR-0188): 80 %,
/// or the level its card holds it at plus 30 points, whichever is further,
/// within the range the card takes (`proof::away_from`) - or why it may
/// not be: HardwareCockpit drives it, or another program, or the card's status has
/// not been read since the service started (`not_ready`).
fn card_duty(
    service: &Service,
    (layout, place): (&hwcockpit_ipc::Layout, usize),
    card: &crate::nvidia::Provable,
) -> Result<(hwcockpit_engine::model::Duty, Option<f32>), &'static str> {
    undriven(service, (layout, place))?;
    let percent = |level: u32| f32::from(u16::try_from(level.min(100)).unwrap_or(0));
    let standing = percent(card.level.ok_or("not_ready")?);
    let duty =
        hwcockpit_engine::proof::away_from(standing, (percent(card.lowest), percent(card.highest)));
    Ok((duty, Some(standing)))
}

/// Answers `proof.cancel` - any session with the right to operate, as with
/// a calibration.
fn proof_cancelled(service: &Service, id: Option<Id>) -> Response {
    let cancelled = service.calibrations.cancel(Kind::Proof);
    answered(id, to_value(&ProofCancelled { cancelled }))
}

/// Answers `identify.cancel` - any session with the right to operate, as
/// with a calibration.
fn identification_cancelled(service: &Service, id: Option<Id>) -> Response {
    let cancelled = service.calibrations.cancel(Kind::Identification);
    answered(id, to_value(&IdentifyCancelled { cancelled }))
}
