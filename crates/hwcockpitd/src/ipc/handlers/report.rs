// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The questions about the service itself.
//!
//! The greeting, the two system questions, the log and the diagnostic report:
//! everything a window asks that is about HardwareCockpit rather than about the
//! machine. Cut out of `ipc.rs` by ADR-0070.

use hwcockpit_ipc::error_code as code;
use hwcockpit_ipc::{
    Hello, HelloResult, Id, LogEntries, LogEntry, LogTail, PROTOCOL_VERSION, Response, Right,
    RpcError, SystemInfo,
};
use serde_json::{Value, json};

use crate::logbuffer::{self, Buffer};

use crate::ipc::rights::unauthorized;
use crate::ipc::{Facts, Params, Service, Session, answered, to_value};

/// Answers `system.status`: what the loop is doing, and under which profile.
pub(in crate::ipc) fn status_of(service: &Service) -> Result<Value, crate::ipc::Unwritable> {
    let mut status = service.board.status();
    status.active_profile = service.settings.active_profile();
    // A machine whose file could not be read shows no curves, and so does one
    // nobody has configured. Only one of the two has something to be done
    // about it, so the two must not look alike (ADR-0062, ADR-0026).
    let sealed = service.settings.sealed();
    status.config_sealed = sealed.as_ref().map(|sealed| sealed.code().to_owned());
    // A file of a newer format is said as what it is, with the way back
    // (ADR-0231): the copy kept before that version moved the format on.
    status.config_too_new = sealed.and_then(|sealed| sealed.too_new).map(|newer| {
        let way_back = service.settings.way_back();
        hwcockpit_ipc::ConfigTooNew {
            found: newer.found,
            known: newer.known,
            kept: way_back.map(|(taken, _)| taken),
            kept_format: way_back.map(|(_, format)| format),
        }
    });
    status.process_memory_bytes = held();
    to_value(&status)
}

/// How much memory this process holds now, for the info page (ADR-0137).
///
/// Asked of Windows with every status and not kept: it is one call that
/// reads counters the kernel keeps anyway, a status comes every three
/// seconds per window, and a figure from an earlier moment is not what the
/// page says it shows.
///
/// `None` where it cannot be read, and then the window shows no figure
/// rather than another one. Why is said in the log, once: a Windows from
/// before the figure was reported gives the same answer to every status,
/// and a line every three seconds would bury the log it is written to.
fn held() -> Option<u64> {
    static SAID: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

    match hwcockpit_platform::process_memory::own() {
        Ok(bytes) => Some(bytes),
        Err(reason) => {
            if !SAID.swap(true, std::sync::atomic::Ordering::Relaxed) {
                tracing::warn!(
                    reason = reason.code(),
                    "the memory this process holds could not be read; the status goes without it"
                );
            }
            None
        }
    }
}

/// Answers `log.tail`: the newest lines the service said (ADR-0034).
///
/// `audit` says whether this session may see the audit lines.
pub(in crate::ipc) fn lines_of(
    service: &Service,
    params: Params<'_>,
    audit: bool,
    id: Option<Id>,
) -> Response {
    match tail(&service.log, params, audit) {
        Ok(entries) => answered(id, to_value(&LogEntries { entries })),
        Err(refusal) => Response::failed(id, refusal),
    }
}

/// The lines a client asked for, and is allowed to see: the newest at or above
/// a level (ADR-0034).
///
/// A level this build does not know, or none at all, is `info` - where
/// somebody looking for a fault starts. A number of nought is a mistake in
/// the asking rather than a request for nothing, so it gets the default
/// too. The buffer has a ceiling of its own above that.
///
/// **The audit is not for every reader**. `log.tail` needs only
/// `read`, which every interactively logged-on user has (ADR-0006), and the
/// audit lines carry the account name of whoever made each change. A standard
/// user could read who had been at this machine and what they altered. So the
/// lines are kept out unless the asker may operate - the same right that lets
/// somebody make an entry in the first place.
///
/// Kept out and not blanked: a line that says "something was hidden here" is
/// still an answer about somebody else's activity.
///
/// The disk keeps the same lines from the same readers (ADR-0084):
/// they go into `audit\`, which only SYSTEM and the administrators may read,
/// and not into the log every user may. The diagnostic report reads the log
/// and so does not carry them either.
///
/// Without parameters, the defaults. With parameters that cannot be read, or
/// a level that is none of the five, a refusal that says so - they
/// used to be read as no parameters at all, and somebody asking for `warn`
/// spelled `warning` got every line at `info` without a word.
fn tail(log: &Buffer, params: Params<'_>, audit: bool) -> Result<Vec<LogEntry>, RpcError> {
    /// How many lines an asker who names no number gets.
    const ENOUGH: u32 = 200;

    // None for no parameters - absent, or `null` - and the defaults then.
    let asked: LogTail = crate::ipc::params_of::<Option<LogTail>>(params)?.unwrap_or_default();
    let level = match asked.level.as_deref() {
        None => tracing::Level::INFO,
        Some(name) => logbuffer::level_named(name).ok_or_else(|| {
            RpcError::with_data(
                code::INVALID_PARAMS,
                "invalid_params",
                json!({ "level": crate::ipc::echoed(name) }),
            )
        })?,
    };
    let limit = asked.limit.filter(|limit| *limit > 0).unwrap_or(ENOUGH);
    Ok(log.tail(level, limit as usize, audit))
}

/// Answers `diagnostics.report`: the hardware report as text (ADR-0043).
///
/// One at a time (ADR-0068). Behind "operate" rather than "read": it detects
/// and reads a whole register block, and somebody who may only look should not
/// be able to put that on the bus.
pub(in crate::ipc) fn reported(
    service: &Service,
    session: &mut Session,
    id: Option<Id>,
) -> Response {
    if !session.may(Right::Operate) {
        return unauthorized(id, Right::Operate);
    }
    let Some(_building) = service.reports.claim() else {
        return Response::failed(
            id,
            RpcError::with_data(
                code::BUSY,
                "busy",
                json!({ "running": "diagnostics.report" }),
            ),
        );
    };
    // Held until the answer is built, and given back by dropping.
    // With the switches of the configuration in force: the EC's registers
    // only where somebody switched their reading on (ADR-0181), the SMU's
    // table likewise (ADR-0183); and with the SMBus scan the service made at
    // its start, which the report shows rather than repeats (ADR-0160).
    let general = &service.settings.current().general;
    let report = crate::diagnose::build(&crate::diagnose::Asked {
        embedded_controller: general.embedded_controller,
        smu_table: general.smu_table,
        asus_firmware_fans: general.asus_firmware_fans,
        unread: None,
        running: Some(crate::diagnose::Running {
            module_scan: service.facts.module_scan.clone(),
            smu: service.facts.smu.get(),
            // What the source of the notebook's fans says and keeps
            // (ADR-0185): a stopped source is not asked behind.
            notebook_fans: service
                .facts
                .notebook_fans
                .get()
                .map(|said| (said, service.facts.notebook_fans.record())),
        }),
    });
    answered(
        id,
        to_value(&hwcockpit_ipc::methods::DiagnosticReport {
            text: report.text,
            // The report's own name and not the machine's. It is the
            // token in the header, so a file and its contents match - and it
            // says nothing about whose machine this was.
            report: report.token,
        }),
    )
}

/// Answers `session.hello`.
pub(in crate::ipc) fn hello(
    facts: &Facts,
    session: &mut Session,
    id: Option<Id>,
    params: Params<'_>,
) -> Response {
    let hello: Hello = match crate::ipc::params_of(params) {
        Ok(hello) => hello,
        Err(refusal) => return Response::failed(id, refusal),
    };

    // Before 1.0 the version must match exactly (`ipc.md`, section 3).
    if hello.protocol != PROTOCOL_VERSION {
        return Response::failed(
            id,
            RpcError::with_data(
                code::PROTOCOL_MISMATCH,
                "protocol_mismatch",
                json!({ "server": PROTOCOL_VERSION, "client": hello.protocol }),
            ),
        );
    }

    session.greeted = true;
    answered(
        id,
        to_value(&HelloResult {
            protocol: PROTOCOL_VERSION,
            server: facts.service.clone(),
            user: session.user.clone(),
            rights: session.rights.clone(),
        }),
    )
}

/// Answers `system.info`.
///
/// The emergency rule is described as it runs, which is what the machine
/// gives or what the configuration in force sets (ADR-0142) - so the
/// description is made here, when somebody asks, and not once at the start.
pub(in crate::ipc) fn about(
    facts: &Facts,
    service: &Service,
) -> Result<Value, crate::ipc::Unwritable> {
    let logging = &service.logging;
    let safety = &service.settings.current().safety;
    to_value(&SystemInfo {
        // Read once at start (ADR-0210).
        windows: facts.windows.clone(),
        // As Windows said it last, with the hour's changes (ADR-0210).
        power_plan: facts.power_plan.get(crate::ipc::now_ms()),
        service: facts.service.clone(),
        protocol: PROTOCOL_VERSION,
        driver: facts.driver.clone(),
        // A chip proven on this machine says so (ADR-0173).
        chips: facts
            .chips
            .iter()
            .map(|chip| {
                let mut chip = chip.clone();
                let board = crate::proven::Board::of(facts.board.as_ref());
                if chip.writing.as_deref() == Some("unproven")
                    && facts.proven.holds(&chip.prefix, &board)
                {
                    chip.writing = Some("proven".to_owned());
                }
                if chip.consent.is_some() && facts.proven.consented(&chip.prefix, &board) {
                    chip.consent = Some("given".to_owned());
                }
                chip
            })
            .collect(),
        sources: facts.sources(),
        warnings: facts.warnings.clone(),
        logging: logging.about(),
        // As the processor stands now (ADR-0151): the throttling point and
        // the rule by itself follow what the registers said last.
        processor: facts.processor.clone().map(|mut processor| {
            if let Some(point) = facts
                .emergency
                .as_ref()
                .and_then(crate::emergency::Given::point)
            {
                processor.tj_max_celsius = Some(point.tj_max);
                processor.throttle_celsius = Some(point.throttle);
                processor.tcc_offset_kelvin = Some(point.offset());
            }
            // And the SMU's table as its part says it now (ADR-0183).
            processor.smu = facts.smu.get();
            processor
        }),
        emergency: facts
            .emergency
            .as_ref()
            .map(|given| crate::emergency::describe(&given.now(), safety)),
        // As the drives said about themselves last (ADR-0253): the loop
        // takes its rules from the same (`emergency::Devices`).
        emergency_devices: service
            .drives
            .with(|drives| crate::emergency::describe_devices(&facts.graphics, drives)),
        graphics: facts.graphics.clone(),
        memory_modules: facts.memory_modules.clone(),
        module_temperatures: facts.module_temperatures.clone(),
        board: facts.board.clone(),
        // As their source found them last (ADR-0182), each with the
        // firmware version the writable side asked it for (ADR-0288).
        usb: facts
            .usb
            .devices()
            .into_iter()
            .map(|mut device| {
                device.firmware = device
                    .prefix
                    .as_deref()
                    .and_then(|prefix| facts.usb.firmware_of(prefix));
                device
            })
            .collect(),
        // As their source read them last (ADR-0186).
        batteries: facts.batteries.batteries(),
        // As its source says it now (ADR-0181).
        embedded_controller: facts.embedded_controller.get(),
        // As their source says it now (ADR-0185).
        notebook_fans: facts.notebook_fans.get(),
        // What `build.rs` asked git when this program was built (ADR-0128).
        build: Some(hwcockpit_ipc::Build {
            commit: env!("HWCOCKPIT_COMMIT").to_owned(),
            committed: env!("HWCOCKPIT_COMMITTED").to_owned(),
        }),
    })
}
