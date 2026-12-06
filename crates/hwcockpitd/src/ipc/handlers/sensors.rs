// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! What a window asks about the sensors.
//!
//! The layout, the history, and the lists that are not sensors but are
//! asked for the same way - the drives, the network interfaces and, since
//! ADR-0153, the programs that hold the most memory. Cut out of `ipc.rs` by
//! ADR-0070.

use hwcockpit_engine::model::SensorId;
use hwcockpit_ipc::{
    DriveList, HistoryRequest, HistoryResult, HistorySeries, Id, Layout, MAX_PROGRAMS, NetworkList,
    ProgramBusy, ProgramHeld, ProgramsAsked, ProgramsBusy, ProgramsHeld, Response, Right,
};
use serde_json::Value;

use crate::history::Recorder;

use crate::ipc::board::Board;
use crate::ipc::rights::{guarded, permitted};
use crate::ipc::{Call, Facts, Params, Service, Session, to_value};

/// How many sensors one history request may ask about.
///
/// An hour of one sensor is a few thousand numbers; an hour of five hundred
/// would be a message nobody meant to ask for. A chart shows a handful of
/// lines, and a client that wants more can ask twice.
const MAX_HISTORY_IDS: usize = 32;

/// Answers `sensors.list`: the layout, with the readings marked that come
/// from a chip whose map is not confirmed.
pub(in crate::ipc) fn layout_of(
    service: &Service,
    board: &Board,
) -> Result<Value, crate::ipc::Unwritable> {
    to_value(&marked(board.layout(), &service.facts))
}

/// Marks every reading that came from a chip whose map is not confirmed
/// (ADR-0043).
///
/// Sensor and chip are matched by the identifier prefix, which is not a guess
/// about the naming: both come from the same `hardware::slug`, and a sensor
/// of that chip is called `<prefix>/...` by construction.
///
/// Everything else keeps no marking at all - the processor, the drives, the
/// network and a chip resting on a dump. A marking that appeared everywhere
/// would say nothing anywhere.
pub(in crate::ipc) fn marked(mut layout: Layout, facts: &Facts) -> Layout {
    // What writing rests on, at every output of a chip of an unproven
    // family (ADR-0173) - whatever its readings' trust, and
    // not once a proof run has passed on it here.
    let board = crate::proven::Board::of(facts.board.as_ref());
    for chip in &facts.chips {
        if chip.writing.as_deref() != Some("unproven") || facts.proven.holds(&chip.prefix, &board) {
            continue;
        }
        let prefix = format!("{}/", chip.prefix);
        for control in &mut layout.controls {
            if control.id.starts_with(&prefix) {
                control.writing.clone_from(&chip.writing);
            }
        }
    }
    // And at every output of a USB device written on the template's word
    // (ADR-0182), until its own proof run has passed here: the
    // same mark, since a device stands for no other of its model. A Kraken X
    // whose firmware is not the one the write is known for says that
    // instead, proven or not: it is `writable: false` whatever its proof
    // (ADR-0288).
    for device in facts.usb.written() {
        let code = if device.other_firmware {
            "firmware"
        } else if facts.proven.holds_device(&device.identity) {
            continue;
        } else {
            "unproven"
        };
        let prefix = format!("{}/", device.prefix);
        for control in &mut layout.controls {
            if control.id.starts_with(&prefix) {
                control.writing = Some(code.to_owned());
            }
        }
    }
    // And at every NVIDIA cooler of the newer interface whose card's model
    // no proof has passed on here (ADR-0188): written on the template's
    // layout, `writable: false` until that proof, which it waits for.
    for card in facts.cards.all() {
        if facts.proven.holds_device(&card.identity) {
            continue;
        }
        for control in &mut layout.controls {
            if control.id == card.control {
                control.writing = Some("unproven".to_owned());
            }
        }
    }
    // And at every NVIDIA cooler no proof run can prove (ADR-0177,
    // ADR-0188): one written through `SetCoolerLevels`, or one the card
    // reports no speed of its own for. It stays `writable: false` for good,
    // and without a word the window shows an output that takes nothing and
    // does not say why (decided on 2026-11-28).
    let provable = facts.cards.all();
    for control in &mut layout.controls {
        if control.id.starts_with(crate::nvidia::COOLERS)
            && !control.writable
            && control.writing.is_none()
            && !provable.iter().any(|cooler| cooler.control == control.id)
        {
            control.writing = Some("unmeasured".to_owned());
        }
    }
    // And at every output of a device that cannot be told apart from
    // another (ADR-0228), whatever was said above: offered, and not
    // regulated until somebody says which is which.
    for prefix in &facts.unassigned {
        let prefix = format!("{prefix}/");
        for control in &mut layout.controls {
            if control.id.starts_with(&prefix) {
                control.writing = Some("unassigned".to_owned());
            }
        }
    }
    // Every source that declares a level (ADR-0047): the chips, and the
    // processor where its register path is not the vendor's.
    for source in facts.sources() {
        for sensor in &mut layout.sensors {
            if sensor.id.starts_with(&source.prefix) {
                sensor.trust = Some(source.trust.clone());
            }
        }
        // The outputs of a chip too: the duty it reports and the speed
        // beside it come through the same unconfirmed map as its
        // temperatures, and a marking that stopped at the sensors would
        // teach that an unmarked number is a checked one.
        for control in &mut layout.controls {
            if control.id.starts_with(&source.prefix) {
                control.trust = Some(source.trust.clone());
            }
        }
    }
    layout
}

/// Answers the lists that are not sensors, for whoever may read: `storage.list`,
/// `network.list` and `memory.programs`. One entry for the three in the
/// service's dispatch, as the configuration's methods have one.
pub(in crate::ipc) fn listed(
    service: &Service,
    session: &Session,
    request: &Call<'_>,
    id: Option<Id>,
) -> Response {
    match request.method.as_str() {
        "storage.list" => guarded(session, Right::Read, id, || drives_of(service)),
        "network.list" => guarded(session, Right::Read, id, || interfaces_of(service)),
        "processor.programs" => permitted(session, Right::Read, id, |id| {
            busiest_of(&service.busiest, request, id)
        }),
        _ => permitted(session, Right::Read, id, |id| programs_of(request, id)),
    }
}

/// Answers `storage.list`: the drives, as they last described themselves
/// (F-034, ADR-0033).
pub(in crate::ipc) fn drives_of(service: &Service) -> Result<Value, crate::ipc::Unwritable> {
    to_value(&DriveList {
        drives: service.drives.list(),
    })
}

/// Answers `network.list`: the interfaces, likewise (F-036, ADR-0035).
pub(in crate::ipc) fn interfaces_of(service: &Service) -> Result<Value, crate::ipc::Unwritable> {
    to_value(&NetworkList {
        interfaces: service.interfaces.list(),
    })
}

/// Answers `memory.programs`: the programs that hold the most memory, read
/// from Windows when asked (F-035, ADR-0153).
///
/// Read here, on the session's thread, and never on the control loop's. A
/// pass over the machine's processes took 6 to 7 ms on a notebook
/// (measured on 2026-10-15 without elevation, five passes). The list is kept
/// for [`BUSIEST_FRESH`] and answers every question in that time, cut to
/// what was asked and to [`MAX_PROGRAMS`] ([`HEAVIEST`]; until 2026-10-24
/// each question was a pass of its own). A list that cannot be read is an answer that says why
/// (`why`), not a refusal - the window draws the reason where the list would
/// stand. Parameters that cannot be read are `invalid_params`.
pub(in crate::ipc) fn programs_of(request: &Call<'_>, id: Option<Id>) -> Response {
    let asked: ProgramsAsked = match crate::ipc::params_of(request.params) {
        Ok(asked) => asked,
        Err(refusal) => return Response::failed(id, refusal),
    };
    let limit = asked.limit.min(MAX_PROGRAMS) as usize;
    // A list younger than `BUSIEST_FRESH` answers again, cut to what is
    // asked: every reader could ask a few hundred times a second, and each
    // question was a pass over every process of the machine on a thread of
    // the LocalSystem service. Read whole,
    // so that one list serves every limit.
    let mut last = HEAVIEST
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    if let Some((taken, held)) = last.as_ref()
        && taken.elapsed() < BUSIEST_FRESH
    {
        let mut held = held.clone();
        held.programs.truncate(limit);
        return crate::ipc::answered(id, to_value(&held));
    }
    let started = std::time::Instant::now();
    let held = match hwcockpit_platform::process_memory::programs(MAX_PROGRAMS as usize) {
        Ok(found) => ProgramsHeld {
            programs: found
                .programs
                .into_iter()
                .map(|program| ProgramHeld {
                    name: program.name,
                    processes: program.processes,
                    bytes: program.bytes,
                })
                .collect(),
            unread: found.unread,
            why: None,
        },
        Err(reason) => ProgramsHeld {
            programs: Vec::new(),
            unread: 0,
            why: Some(reason.code().to_owned()),
        },
    };
    tracing::debug!(
        elapsed_ms = started.elapsed().as_secs_f64() * 1000.0,
        programs = held.programs.len(),
        unread = held.unread,
        why = held.why.as_deref().unwrap_or(""),
        "the programs that hold the most memory, read"
    );
    *last = Some((std::time::Instant::now(), held.clone()));
    drop(last);
    let mut held = held;
    held.programs.truncate(limit);
    crate::ipc::answered(id, to_value(&held))
}

/// The last list `memory.programs` read, and when. One for the
/// service, as there is one machine to list.
static HEAVIEST: std::sync::Mutex<Option<(std::time::Instant, ProgramsHeld)>> =
    std::sync::Mutex::new(None);

/// What `processor.programs` keeps between two questions (ADR-0155): the
/// last reading of every process's processor time, and the answer made
/// from it.
///
/// Shared by every session, so that two windows asking every five seconds
/// make one reading between them and not two: a question that comes less
/// than [`BUSIEST_FRESH`] after the last reading is answered with that
/// reading's answer. A reading older than [`BUSIEST_STALE`] is no longer
/// "the last few seconds" - the page was closed in between - and the next
/// question starts afresh with `measuring`.
#[derive(Debug, Clone, Default)]
pub(crate) struct Busiest(std::sync::Arc<std::sync::Mutex<Option<Kept>>>);

/// The last reading and what it was answered with.
#[derive(Debug)]
pub(crate) struct Kept {
    pass: hwcockpit_platform::process_memory::Pass,
    taken: std::time::Instant,
    /// The list, or `None` for the first reading, which had nothing to
    /// compare with.
    answer: Option<Vec<ProgramBusy>>,
}

/// A reading younger than this answers the next question itself.
const BUSIEST_FRESH: std::time::Duration = std::time::Duration::from_secs(2);

/// A reading older than this is not compared with: the share would be over
/// a stretch nobody asked about.
const BUSIEST_STALE: std::time::Duration = std::time::Duration::from_secs(60);

/// Answers `processor.programs`: the programs that used the most of the
/// processor since the last reading (F-033, ADR-0155).
///
/// Read on the session's thread, never on the control loop's, like
/// `memory.programs`. A poisoned lock is taken as it is: what it guards is a
/// reading, not an invariant, and the worst a half-written one does is give
/// one odd share - no panic in the service path.
pub(in crate::ipc) fn busiest_of(
    busiest: &Busiest,
    request: &Call<'_>,
    id: Option<Id>,
) -> Response {
    let asked: ProgramsAsked = match crate::ipc::params_of(request.params) {
        Ok(asked) => asked,
        Err(refusal) => return Response::failed(id, refusal),
    };
    let limit = asked.limit.min(MAX_PROGRAMS) as usize;
    let mut kept = busiest
        .0
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let fresh = kept
        .as_ref()
        .filter(|last| last.taken.elapsed() < BUSIEST_FRESH)
        .map(|last| last.answer.clone());
    let answer = match fresh {
        Some(answer) => answer,
        None => match hwcockpit_platform::process_memory::pass() {
            Ok(now) => {
                let answer = kept
                    .as_ref()
                    .filter(|last| last.taken.elapsed() <= BUSIEST_STALE)
                    .map(|last| {
                        hwcockpit_platform::process_memory::busiest(
                            &last.pass,
                            &now,
                            MAX_PROGRAMS as usize,
                        )
                        .into_iter()
                        .map(|busy| ProgramBusy {
                            name: busy.name,
                            processes: busy.processes,
                            share: busy.share,
                        })
                        .collect::<Vec<_>>()
                    });
                *kept = Some(Kept {
                    pass: now,
                    taken: std::time::Instant::now(),
                    answer: answer.clone(),
                });
                answer
            }
            Err(reason) => {
                return crate::ipc::answered(
                    id,
                    to_value(&ProgramsBusy {
                        programs: Vec::new(),
                        measuring: false,
                        why: Some(reason.code().to_owned()),
                    }),
                );
            }
        },
    };
    drop(kept);
    let busy = match answer {
        Some(mut programs) => {
            programs.truncate(limit);
            ProgramsBusy {
                programs,
                measuring: false,
                why: None,
            }
        }
        None => ProgramsBusy {
            programs: Vec::new(),
            measuring: true,
            why: None,
        },
    };
    crate::ipc::answered(id, to_value(&busy))
}

/// Answers `sensors.history`.
///
/// One series per identifier asked for, in that order - a chart pairs them
/// by position (`ipc.md`). One the service has never seen, or one that is
/// not an identifier at all, comes back in its place with no values: a chart
/// asking for a sensor that has gone should draw nothing, not stop. A
/// malformed one used to be left out, and every series after it then sat in
/// the place of the one before. At most [`MAX_HISTORY_IDS`]
/// identifiers are answered, as `ipc.md` says.
///
/// Parameters that cannot be read are an empty answer and not a refusal, on
/// purpose and unlike the other methods: a chart that asked badly draws
/// nothing rather than stopping (the test
/// `a_history_request_without_parameters_draws_nothing_rather_than_failing`).
pub(in crate::ipc) fn past(history: &Recorder, params: Params<'_>) -> HistoryResult {
    let Ok(asked) = crate::ipc::params_of::<HistoryRequest>(params) else {
        return HistoryResult {
            t: Vec::new(),
            series: Vec::new(),
            minutes: Vec::new(),
        };
    };

    let asked_ids: Vec<&String> = asked.ids.iter().take(MAX_HISTORY_IDS).collect();
    let ids: Vec<SensorId> = asked_ids
        .iter()
        .filter_map(|id| SensorId::new((*id).clone()).ok())
        .collect();

    let slice = history.read(&ids, asked.from, asked.to);
    let mut read = slice.series.into_iter().zip(slice.coarse);
    let series = asked_ids
        .into_iter()
        .map(|id| match SensorId::new(id.clone()) {
            // `read` follows `ids`, which are the well-formed ones in order.
            Ok(_) => read.next().map_or_else(
                || HistorySeries {
                    id: id.clone(),
                    values: Vec::new(),
                    coarse: Vec::new(),
                },
                |((sensor, values), (_, minutes))| HistorySeries {
                    id: sensor.as_str().to_owned(),
                    values,
                    coarse: minutes.iter().map(|minute| on_the_wire(*minute)).collect(),
                },
            ),
            Err(_) => HistorySeries {
                id: id.clone(),
                values: Vec::new(),
                coarse: Vec::new(),
            },
        })
        .collect();
    HistoryResult {
        t: slice.times,
        series,
        minutes: slice.minutes,
    }
}

/// A minute as the protocol carries it: `null` where the service holds
/// `NaN` (ADR-0056).
fn on_the_wire([mean, low, high]: crate::history::Minute) -> hwcockpit_ipc::Minute {
    let valid = |value: f32| (!value.is_nan()).then_some(value);
    (valid(mean), valid(low), valid(high))
}

#[cfg(test)]
mod tests {
    use super::*;

    use hwcockpit_ipc::SensorInfo;

    use crate::ipc::tests::facts;

    /// A reading of an unconfirmed chip carries its level; everything else
    /// carries nothing.
    #[test]
    fn only_what_is_unconfirmed_is_marked() {
        let layout = Layout {
            layout: 1,
            sensors: vec![
                SensorInfo {
                    wiring: None,
                    id: "lpc/it8688e/temp/0".to_owned(),
                    kind: "temperature".to_owned(),
                    name: "SYSTIN".to_owned(),
                    trust: None,
                },
                SensorInfo {
                    wiring: None,
                    id: "cpu/0/temp/package".to_owned(),
                    kind: "temperature".to_owned(),
                    name: "CPU Package".to_owned(),
                    trust: None,
                },
            ],
            controls: Vec::new(),
        };

        let mut facts = facts();
        facts.chips = vec![hwcockpit_ipc::ChipInfo {
            model: "ITE IT8688E".to_owned(),
            prefix: "lpc/it8688e".to_owned(),
            trust: "from-tables".to_owned(),
            writing: None,
            consent: None,
            writable: false,
        }];

        let marked = marked(layout, &facts);
        assert_eq!(
            marked.sensors[0].trust.as_deref(),
            Some("from-tables"),
            "the chip's own reading says what it rests on"
        );
        assert_eq!(
            marked.sensors[1].trust, None,
            "the processor is not this chip's business"
        );
    }

    /// An NVIDIA card's fans read through the newer coolers' interface carry
    /// "from tables", as the graphics class declared them when it opened
    /// (`Found::trust` in `crates/hwcockpitd/src/nvidia.rs`); its temperature
    /// does not, nor does another card's fan.
    #[test]
    fn a_card_s_fans_of_the_newer_interface_are_marked() {
        let sensor = |id: &str, kind: &str| SensorInfo {
            wiring: None,
            id: id.to_owned(),
            kind: kind.to_owned(),
            name: id.to_owned(),
            trust: None,
        };
        let layout = Layout {
            layout: 1,
            sensors: vec![
                sensor("gpu/nvidia/0/temp/core", "temperature"),
                sensor("gpu/nvidia/0/fan/0", "speed"),
                sensor("gpu/nvidia/0/fan/1", "speed"),
                sensor("gpu/nvidia/1/fan/0", "speed"),
            ],
            controls: Vec::new(),
        };
        let mut facts = facts();
        facts.graphics_trust = vec![hwcockpit_ipc::SourceTrust {
            prefix: "gpu/nvidia/0/fan/".to_owned(),
            trust: "from-tables".to_owned(),
        }];
        let trust: Vec<Option<String>> = marked(layout, &facts)
            .sensors
            .into_iter()
            .map(|sensor| sensor.trust)
            .collect();
        assert_eq!(
            trust,
            [
                None,
                Some("from-tables".to_owned()),
                Some("from-tables".to_owned()),
                None
            ]
        );
    }

    /// On AMD the processor's temperatures carry "from tables", its power
    /// does not; on Intel nothing does (ADR-0047).
    #[test]
    fn an_amd_processor_s_temperatures_are_marked_and_intel_s_are_not() {
        let processor = |vendor: &str| -> hwcockpit_ipc::ProcessorInfo {
            serde_json::from_value(serde_json::json!({
                "vendor": vendor, "brand": "x", "family": 25, "model": 97,
                "sensor": "tctl", "reading": "tctl",
                "module": { "name": "x", "release": "1" }
            }))
            .expect("a processor")
        };
        let sensor = |id: &str| SensorInfo {
            wiring: None,
            id: id.to_owned(),
            kind: "temperature".to_owned(),
            name: id.to_owned(),
            trust: None,
        };
        let layout = || Layout {
            layout: 1,
            sensors: vec![
                sensor("cpu/0/temp/tctl"),
                sensor("cpu/0/temp/ccd-1"),
                sensor("cpu/0/power/package"),
                // The SMU's table (ADR-0183), and a core's clock from its
                // registers, which is not the table's.
                sensor("cpu/0/current/tdc"),
                sensor("cpu/0/clock/memory"),
                sensor("cpu/0/clock/core-0"),
            ],
            controls: Vec::new(),
        };

        let mut facts = facts();
        facts.processor = Some(processor("amd"));
        let marked_amd = marked(layout(), &facts);
        let trust: Vec<Option<&str>> = marked_amd
            .sensors
            .iter()
            .map(|sensor| sensor.trust.as_deref())
            .collect();
        assert_eq!(
            trust,
            vec![
                Some("from-tables"),
                Some("from-tables"),
                None,
                Some("from-tables"),
                Some("from-tables"),
                None
            ]
        );
        assert_eq!(facts.sources().len(), 5);

        facts.processor = Some(processor("intel"));
        let marked_intel = marked(layout(), &facts);
        assert!(
            marked_intel
                .sensors
                .iter()
                .all(|sensor| sensor.trust.is_none())
        );
        assert_eq!(facts.sources(), [] as [hwcockpit_ipc::SourceTrust; 0]);
    }

    /// ADR-0184: on Meteor Lake the telemetry's memory throughput carries
    /// "from tables", its temperatures and powers do not; on a pair that
    /// rests on Intel's description alone every reading does; the
    /// processor's own readings never do.
    #[test]
    fn the_telemetry_s_unproven_readings_are_marked() {
        let processor = |family: &str| -> hwcockpit_ipc::ProcessorInfo {
            serde_json::from_value(serde_json::json!({
                "vendor": "intel", "brand": "x", "family": 6, "model": 170,
                "sensor": "cpu/0/temp/package", "reading": "package",
                "module": { "name": "x", "release": "1" },
                "telemetry": {
                    "state": "reading", "device": "8086:7D0D",
                    "family": family, "measured": family == "meteor_lake",
                    "regions": [],
                    "sensors": {
                        "pch": "cpu/0/temp/pch",
                        "dram": "memory/0/temp/dram",
                        "ia_power": "cpu/0/power/vr-ia",
                        "memory_read": "memory/0/throughput/read"
                    }
                }
            }))
            .expect("a processor")
        };
        let sensor = |id: &str| SensorInfo {
            wiring: None,
            id: id.to_owned(),
            kind: "temperature".to_owned(),
            name: id.to_owned(),
            trust: None,
        };
        let layout = || Layout {
            layout: 1,
            sensors: vec![
                sensor("cpu/0/temp/package"),
                sensor("cpu/0/temp/pch"),
                sensor("memory/0/temp/dram"),
                sensor("cpu/0/power/vr-ia"),
                sensor("memory/0/throughput/read"),
                sensor("cpu/0/power/package"),
            ],
            controls: Vec::new(),
        };
        let trust = |facts: &Facts| -> Vec<Option<String>> {
            marked(layout(), facts)
                .sensors
                .into_iter()
                .map(|sensor| sensor.trust)
                .collect()
        };
        let tables = Some("from-tables".to_owned());
        let mut facts = facts();
        facts.processor = Some(processor("meteor_lake"));
        assert_eq!(
            trust(&facts),
            [None, None, None, None, tables.clone(), None]
        );
        facts.processor = Some(processor("lunar_lake"));
        assert_eq!(
            trust(&facts),
            [
                None,
                tables.clone(),
                tables.clone(),
                tables.clone(),
                tables,
                None
            ]
        );
    }

    /// A chip resting on a dump leaves its readings unmarked.
    ///
    /// A marking that appeared everywhere would say nothing anywhere.
    #[test]
    fn a_confirmed_chip_marks_nothing() {
        let layout = Layout {
            layout: 1,
            sensors: vec![SensorInfo {
                wiring: None,
                id: "lpc/nct6791d/temp/0".to_owned(),
                kind: "temperature".to_owned(),
                name: "SYSTIN".to_owned(),
                trust: None,
            }],
            controls: Vec::new(),
        };

        let mut facts = facts();
        facts.chips = vec![hwcockpit_ipc::ChipInfo {
            model: "Nuvoton NCT6791D".to_owned(),
            prefix: "lpc/nct6791d".to_owned(),
            trust: "read-verified".to_owned(),
            writing: None,
            consent: None,
            writable: false,
        }];

        assert_eq!(marked(layout, &facts).sensors[0].trust, None);
    }

    /// The outputs of a chip of an unproven family carry that (ADR-0173), the
    /// readings beside them and other chips' outputs not.
    #[test]
    fn an_unproven_chip_marks_its_outputs() {
        let control = |id: &str| hwcockpit_ipc::ControlInfo {
            id: id.to_owned(),
            name: "Fan".to_owned(),
            min_duty: 0.0,
            supports_zero: true,
            stopping_needs_release: false,
            no_firmware_automatic: false,
            writable: true,
            trust: None,
            writing: None,
            tachometer: None,
        };
        let layout = Layout {
            layout: 1,
            sensors: vec![SensorInfo {
                wiring: None,
                id: "lpc/it8688e/temp/0".to_owned(),
                kind: "temperature".to_owned(),
                name: "SYSTIN".to_owned(),
                trust: None,
            }],
            controls: vec![control("lpc/it8688e/pwm/0"), control("lpc/nct6791d/pwm/0")],
        };

        let mut facts = facts();
        facts.chips = vec![
            hwcockpit_ipc::ChipInfo {
                model: "ITE IT8688E".to_owned(),
                prefix: "lpc/it8688e".to_owned(),
                trust: "read-verified".to_owned(),
                writing: Some("unproven".to_owned()),
                consent: None,
                writable: true,
            },
            hwcockpit_ipc::ChipInfo {
                model: "Nuvoton NCT6791D".to_owned(),
                prefix: "lpc/nct6791d".to_owned(),
                trust: "read-verified".to_owned(),
                writing: Some("proven".to_owned()),
                consent: None,
                writable: true,
            },
        ];

        let marked = marked(layout, &facts);
        assert_eq!(marked.controls[0].writing.as_deref(), Some("unproven"));
        assert_eq!(marked.controls[1].writing, None, "proven needs no mark");
        assert_eq!(marked.sensors[0].trust, None, "its readings are confirmed");
    }

    /// The outputs of a card that cannot be told apart from another carry
    /// `unassigned` (ADR-0228), and only theirs.
    #[test]
    fn the_outputs_of_a_card_that_cannot_be_told_apart_say_so() {
        let control = |id: &str| hwcockpit_ipc::ControlInfo {
            id: id.to_owned(),
            name: "GPU Fan 1".to_owned(),
            min_duty: 30.0,
            supports_zero: false,
            stopping_needs_release: true,
            no_firmware_automatic: false,
            writable: false,
            trust: None,
            writing: None,
            tachometer: None,
        };
        let layout = Layout {
            layout: 1,
            sensors: Vec::new(),
            controls: vec![
                control("gpu/nvidia/0/cooler/0"),
                control("gpu/nvidia/1/cooler/0"),
                control("gpu/nvidia/10/cooler/0"),
            ],
        };
        let mut facts = facts();
        facts.unassigned = vec!["gpu/nvidia/0".to_owned(), "gpu/nvidia/1".to_owned()];

        let marked = marked(layout, &facts);
        assert_eq!(marked.controls[0].writing.as_deref(), Some("unassigned"));
        assert_eq!(marked.controls[1].writing.as_deref(), Some("unassigned"));
        assert_ne!(
            marked.controls[2].writing.as_deref(),
            Some("unassigned"),
            "another card's prefix"
        );
    }

    /// An NVIDIA cooler no proof run can prove says so (`unmeasured`): it is
    /// never written, and the window has a word for why. One a proof run can
    /// prove waits for it as `unproven`, and a written one says nothing.
    #[test]
    fn a_cooler_no_proof_run_can_prove_says_so() {
        let control = |id: &str, writable: bool| hwcockpit_ipc::ControlInfo {
            id: id.to_owned(),
            name: "GPU Fan 1".to_owned(),
            min_duty: 30.0,
            supports_zero: false,
            stopping_needs_release: true,
            no_firmware_automatic: false,
            writable,
            trust: None,
            writing: None,
            tachometer: None,
        };
        let layout = Layout {
            layout: 1,
            sensors: Vec::new(),
            controls: vec![
                control("gpu/nvidia/0/cooler/0", false),
                control("gpu/nvidia/1/cooler/0", false),
                control("gpu/nvidia/2/cooler/0", true),
                control("gpu/amd/0/cooler/0", false),
            ],
        };
        let mut facts = facts();
        facts.cards = crate::nvidia::Models::of_these(vec![crate::nvidia::Provable {
            control: "gpu/nvidia/1/cooler/0".to_owned(),
            prefix: "gpu/nvidia/1".to_owned(),
            name: "NVIDIA GeForce GTX 1650".to_owned(),
            identity: "nvidia:1f82:40261458".to_owned(),
            lowest: 41,
            highest: 100,
            level: None,
        }]);

        let marked = marked(layout, &facts);
        assert_eq!(marked.controls[0].writing.as_deref(), Some("unmeasured"));
        assert_eq!(marked.controls[1].writing.as_deref(), Some("unproven"));
        assert_eq!(marked.controls[2].writing, None, "written, nothing to say");
        assert_eq!(marked.controls[3].writing, None, "another maker's card");
    }

    /// The outputs of a written USB device carry the mark until that
    /// device's own proof run has passed here (ADR-0182).
    #[test]
    fn a_written_usb_device_marks_its_outputs_until_it_is_proven() {
        let control = |id: &str| hwcockpit_ipc::ControlInfo {
            id: id.to_owned(),
            name: "Pump".to_owned(),
            min_duty: 60.0,
            supports_zero: false,
            stopping_needs_release: false,
            no_firmware_automatic: false,
            writable: true,
            trust: None,
            writing: None,
            tachometer: None,
        };
        let layout = Layout {
            layout: 1,
            sensors: Vec::new(),
            controls: vec![
                control("hid/kraken-x/0/control/pump"),
                control("hid/kraken-x/1/control/pump"),
            ],
        };
        let facts = facts();
        facts.usb.set_written(vec![
            crate::usb::WrittenDevice {
                prefix: "hid/kraken-x/0".to_owned(),
                identity: "1E71:170E:0000000000000001".to_owned(),
                title: "NZXT Kraken X".to_owned(),
                firmware: Some("6.2.0".to_owned()),
                other_firmware: false,
            },
            crate::usb::WrittenDevice {
                prefix: "hid/kraken-x/1".to_owned(),
                identity: "1E71:170E:0000000000000002".to_owned(),
                title: "NZXT Kraken X".to_owned(),
                firmware: Some("6.2.0".to_owned()),
                other_firmware: false,
            },
        ]);
        facts
            .proven
            .add_device(crate::proven::DeviceProof {
                identity: "1E71:170E:0000000000000002".to_owned(),
                model: "NZXT Kraken X".to_owned(),
                output: "hid/kraken-x/1/control/pump".to_owned(),
                date: "2026-10-20".to_owned(),
            })
            .expect("kept");
        let marked = marked(layout, &facts);
        assert_eq!(marked.controls[0].writing.as_deref(), Some("unproven"));
        assert_eq!(
            marked.controls[1].writing, None,
            "a device proven here, and another of its model is not"
        );
    }

    /// ADR-0288: a Kraken X whose firmware is not the one the write is known
    /// for says so at its outputs - in place of "unproven", and though a
    /// proof of it is kept.
    #[test]
    fn a_kraken_x_of_another_firmware_says_so_proven_or_not() {
        let control = |id: &str| hwcockpit_ipc::ControlInfo {
            id: id.to_owned(),
            name: "Pump".to_owned(),
            min_duty: 60.0,
            supports_zero: false,
            stopping_needs_release: false,
            no_firmware_automatic: false,
            writable: false,
            trust: None,
            writing: None,
            tachometer: None,
        };
        let layout = Layout {
            layout: 1,
            sensors: Vec::new(),
            controls: vec![
                control("hid/kraken-x/0/control/pump"),
                control("hid/kraken-x/1/control/pump"),
            ],
        };
        let facts = facts();
        let other =
            |prefix: &str, identity: &str, firmware: Option<&str>| crate::usb::WrittenDevice {
                prefix: prefix.to_owned(),
                identity: identity.to_owned(),
                title: "NZXT Kraken X".to_owned(),
                firmware: firmware.map(str::to_owned),
                other_firmware: true,
            };
        facts.usb.set_written(vec![
            // Answered another version, never proven.
            other(
                "hid/kraken-x/0",
                "1E71:170E:0000000000000001",
                Some("4.0.2"),
            ),
            // Answered nothing, proven before.
            other("hid/kraken-x/1", "1E71:170E:0000000000000002", None),
        ]);
        facts
            .proven
            .add_device(crate::proven::DeviceProof {
                identity: "1E71:170E:0000000000000002".to_owned(),
                model: "NZXT Kraken X".to_owned(),
                output: "hid/kraken-x/1/control/pump".to_owned(),
                date: "2026-10-20".to_owned(),
            })
            .expect("kept");
        let marked = marked(layout, &facts);
        assert_eq!(marked.controls[0].writing.as_deref(), Some("firmware"));
        assert_eq!(
            marked.controls[1].writing.as_deref(),
            Some("firmware"),
            "a proof does not outrank the version"
        );
        assert_eq!(
            facts.usb.firmware_of("hid/kraken-x/0").as_deref(),
            Some("4.0.2")
        );
        assert_eq!(facts.usb.firmware_of("hid/kraken-x/1"), None);
    }

    /// What `memory.programs` answered, read back as the window reads it.
    fn programs_answer(params: Option<&Value>) -> Result<ProgramsHeld, String> {
        let request =
            crate::ipc::tests::request("memory.programs", params.cloned().unwrap_or(Value::Null));
        let response = programs_of(&Call::of(&request), None);
        if let Some(error) = response.error {
            return Err(error.message);
        }
        serde_json::from_value(response.result.expect("an answer or an error"))
            .map_err(|problem| problem.to_string())
    }

    /// The machine the tests run on has programs, and the answer names no
    /// more of them than were asked for, the largest first (ADR-0153).
    #[test]
    #[cfg(windows)]
    fn the_programs_are_no_more_than_were_asked_for_and_the_largest_first() {
        let held = programs_answer(Some(&serde_json::json!({ "limit": 5 }))).expect("a list");
        assert_eq!(held.why, None);
        assert!(!held.programs.is_empty() && held.programs.len() <= 5);
        assert!(
            held.programs
                .windows(2)
                .all(|pair| pair[0].bytes >= pair[1].bytes)
        );
    }

    /// However many are asked for, no answer names more than the protocol's
    /// ceiling; and nought asked for is nought answered.
    #[test]
    #[cfg(windows)]
    fn an_answer_never_names_more_than_the_ceiling() {
        let many = programs_answer(Some(&serde_json::json!({ "limit": 1000 }))).expect("a list");
        assert!(many.programs.len() <= MAX_PROGRAMS as usize);
        let none = programs_answer(Some(&serde_json::json!({ "limit": 0 }))).expect("a list");
        assert_eq!(none.programs, [] as [ProgramHeld; 0]);
    }

    /// A question that does not say how many is refused as such, not answered
    /// with a guess.
    #[test]
    fn a_question_without_its_limit_is_invalid() {
        assert_eq!(programs_answer(None), Err("invalid_params".to_owned()));
        assert_eq!(
            programs_answer(Some(&serde_json::json!({ "limit": "five" }))),
            Err("invalid_params".to_owned())
        );
    }

    /// What `processor.programs` answered, read back as the window reads it.
    fn busiest_answer(busiest: &Busiest, limit: u32) -> ProgramsBusy {
        let request =
            crate::ipc::tests::request("processor.programs", serde_json::json!({ "limit": limit }));
        let response = busiest_of(busiest, &Call::of(&request), None);
        assert!(response.error.is_none(), "{:?}", response.error);
        serde_json::from_value(response.result.expect("an answer")).expect("its shape")
    }

    /// Makes the kept reading older, as if the question came that much later.
    fn age(busiest: &Busiest, by: std::time::Duration) {
        let mut kept = busiest.0.lock().expect("the lock");
        let last = kept.as_mut().expect("a kept reading");
        last.taken = last.taken.checked_sub(by).expect("an earlier instant");
    }

    /// The first question has nothing to compare with and says so; one that
    /// comes at once after it is answered from the same reading; one that
    /// comes later has the list, the busiest first (ADR-0155).
    #[test]
    #[cfg(windows)]
    fn the_first_question_measures_and_a_later_one_has_the_list() {
        let busiest = Busiest::default();
        let first = busiest_answer(&busiest, 10);
        assert!(first.measuring && first.programs.is_empty() && first.why.is_none());
        assert_eq!(
            busiest_answer(&busiest, 10),
            first,
            "at once: the same reading"
        );

        // Something to measure: this test keeps a processor busy for a while.
        let until = std::time::Instant::now() + std::time::Duration::from_millis(300);
        let mut spun: u64 = 0;
        while std::time::Instant::now() < until {
            spun = std::hint::black_box(spun.wrapping_add(1));
        }
        age(&busiest, BUSIEST_FRESH);
        let later = busiest_answer(&busiest, 3);
        assert!(!later.measuring && later.why.is_none());
        assert!(!later.programs.is_empty() && later.programs.len() <= 3);
        assert!(
            later
                .programs
                .windows(2)
                .all(|pair| pair[0].share >= pair[1].share)
        );
    }

    /// A reading from before the page was closed is not compared with: the
    /// next question starts afresh.
    #[test]
    #[cfg(windows)]
    fn a_reading_older_than_a_minute_is_not_compared_with() {
        let busiest = Busiest::default();
        assert!(busiest_answer(&busiest, 5).measuring);
        age(&busiest, BUSIEST_STALE + std::time::Duration::from_secs(1));
        assert!(busiest_answer(&busiest, 5).measuring);
    }
}
