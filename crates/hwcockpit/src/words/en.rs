// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! English, the command line's second language (NF-012, ADR-0240).
//!
//! The comments about the wording stand beside the German texts (`de.rs`);
//! what is said here of a text is only where the English differs. Where the
//! German is the window's, word for word, the English is the window's
//! English catalogue's (`crates/hwcockpit-ui/src/words/en.rs`), and the tests
//! at the foot of this file hold it to what that catalogue said on
//! 2026-11-14 (`WINDOW_SAID`). Its vocabulary is this one's: "controls" for
//! what the German calls "regelt", "the board" for "das Mainboard", the
//! rights "Read", "Operate" and "Manage", the quotes “ ” and the apostrophe
//! ’. A moment is written as the window's English writes it for Britain,
//! the day first, strokes between.

use std::fmt::Display;
use std::path::Path;
use std::time::Duration;

use hwcockpit_config::{Config, ExternalKind, FloorChange, LogLevel};
use hwcockpit_ipc::RpcError;
use hwcockpit_ipc::{
    Alarm, DriverInfo, EmergencyInfo, GraphicsInfo, ProcessorInfo, Right, SystemStatus, WindowsInfo,
};
use hwcockpit_platform::scm::StartType;

use super::{
    Deed, Label, Switch, Words, active, chips_of, count, duration, of_a_device, of_the_board,
    unacknowledged, utc_moment,
};
use crate::report::Ended;

/// The English catalogue.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct English;

/// What a calibration does, said before it starts (`calibrate_what`, its
/// first sentence) and its warning (`calibrate_loud`).
const CALIBRATION_WHAT: &str =
    "HardwareCockpit runs this output down once from 100 % to a standstill and back up.";
const CALIBRATION_LOUD: &str =
    "The fan spins up audibly and stops in between. This takes a few minutes.";
/// The two thresholds a calibration found (`result_start`, `result_stop`).
const RESULT_START: &str = "Starts from standstill at";
const RESULT_STOP: &str = "Stops at";
/// After a calibration without a result (`calibration_handed_back`).
const HANDED_BACK: &str = "The fan is back on its previous control. Nothing was saved.";
/// The question where no sensor is named (`calibration_refusal`).
const WHICH_TACHOMETER: &str =
    "Which speed sensor belongs to this fan? Without one, the service does not measure.";
/// What an identification says when nothing followed, and when several did
/// (`identified_none`, its first two sentences; `identified_several`, before
/// its list).
const NONE_FOLLOWED: &str = "No speed sensor followed.";
const NONE_FOLLOWED_ASK: &str = "Is a fan with a speed signal on this header?";
const SEVERAL_FOLLOWED: &str = "Several speed sensors followed – probably a Y-cable:";
/// The title of the window's dialog (`calibrate_title`).
const CALIBRATE_TITLE: &str = "Calibrate fan";
/// What HardwareCockpit regulates (`port`).
const OUTPUT: &str = "Output";
/// The headings of the two tables of `hwcockpit sensors` (`id_label`,
/// `sensors_column`, `control_duty`).
const COLUMN_ID: &str = "ID";
const COLUMN_NAME: &str = "Name";
const COLUMN_VALUE: &str = "Current";
const COLUMN_DUTY: &str = "Duty";
/// The legend under a stale value (`value_stale_why`), behind the mark.
const STALE_LEGEND: &str = "? – Stale value: the source no longer delivers valid readings. The last one is shown; a curve on this sensor is in its failure behaviour.";
/// The protocol's version, by its name (`info_protocol`).
const PROTOCOL_VERSION: &str = "Protocol version";
/// The service is not there (`problem`, `unreachable`).
const UNREACHABLE: &str = "The service is not running or cannot be reached.";
/// The connection dropped (`calibration_problem`, `disconnected`).
const CONNECTION_DROPPED: &str = "The connection to the service broke off.";
/// Who has the fans once the service is stopped (`service_bios`).
const SERVICE_BIOS: &str =
    "The BIOS controls all fans – HardwareCockpit neither controls nor watches.";
/// The three start types (`start_type_name`), and what two of them mean
/// (`start_type_hint`), with the subject written out as in German.
const START_TYPE_AUTOMATIC: &str = "Automatic";
const START_TYPE_MANUAL: &str = "Manual";
const START_TYPE_DISABLED: &str = "Disabled";
const START_AUTOMATIC: &str = "The service starts with Windows.";
const START_DISABLED: &str = "The service cannot be started until the start type is changed again";
/// All outputs at full on request (`all_full_done`).
const ALL_FULL: &str =
    "All fans run at 100 % – without a saved state, until the computer restarts.";
/// Why outputs wait (`calibrate_first_why`, `consent_waiting_why`,
/// `prove_first_why`), and what was seen of a still temperature
/// (`source_still`).
const CALIBRATE_FIRST_WHY: &str =
    "Until a calibration has shown that the fan follows the output, the board keeps it.";
const CONSENT_WAITING: &str = "This chip is written through its embedded controller and has not been checked on any device. Until somebody agrees to the takeover, the board keeps it.";
const PROVE_FIRST_WHY: &str = "This device is written as a template describes it and has not been checked on any device. Until “Prove writing” has passed here, it regulates this output itself.";
const STILL_WHY: &str = "has not moved for 10 min although the load swung";
/// The consent's question and what follows from it (`consent_question`,
/// `consent_given_why`).
const CONSENT_QUESTION: &str = "This chip is written through its embedded controller and has not been checked on any device. Take it over?";
const CONSENT_GIVEN_WHY: &str = "Its outputs are calibrated first and regulated after that; “Prove writing” lifts the mark “Chip unchecked” on this computer.";
/// What follows from agreeing to an output nothing can check beforehand
/// (ADR-0252), word for word the window's (`output_consent_given_why`).
const OUTPUT_CONSENT_GIVEN_WHY: &str = "The output then follows the profile; “Prove writing” on a fan output with a speed signal checks the chip on this computer.";
/// Refusals in the window's words (`unproven_why`, `calibration_refusal`).
const UNPROVEN_REFUSED: &str = "This device has not been proven on this computer yet. Until “Prove writing” has passed, HardwareCockpit writes to it for that proof alone.";
const CARD_REFUSED: &str = "HardwareCockpit neither calibrates nor identifies a graphics card's fan: the card controls it itself, keeps it above its own minimum and cannot stop it.";
/// The line "Notfallregel" without a rule (`service_rule`, `unarmed`).
const RULE_UNARMED: &str = "not ready – it has no source";
/// The same while the rule holds and has nothing to move (`rule_armed`,
/// `at_emergency_threshold`, `rule_nothing_to_move`).
const RULE_HOLDS_NOTHING: &str =
    "ready – processor at the emergency threshold, nothing to move on this computer";
/// The configuration kept changing (`import_refusal`, `conflict`, up to what
/// was saved), and what to do on a console.
const CHANGED_ELSEWHERE: &str = "The configuration was just changed several times in a row somewhere else. Nothing was saved. Please repeat the command.";
/// What an export by a session that may only read leaves out.
const EXPORTED_WITHOUT_ACCOUNTS: &str = "Without the approved accounts and without other accounts’ programs: only whoever may operate HardwareCockpit sees those.";
/// The log level overridden (`log_level_overridden`), behind the label.
const LOG_LEVEL_OVERRIDDEN: &str = "Note             : The environment variable HWCOCKPIT_LOG is set for the service. It decides instead of this setting until it is removed.";
/// No log file (`log_no_file`).
const LOG_NO_FILE: &str = "The service is not writing a log file at the moment: it could not secure its data folder – for instance because it was started without administrator rights.";
/// What the embedded controller, the notebook's fans and the SMU's table
/// cost (`ec_risk`, `af_risk`, `smu_risk`).
const EC_RISK: &str = "The embedded controller belongs to the firmware. HardwareCockpit reads it without the firmware’s lock, which cannot be reached on Windows. If the firmware accesses it at the same moment, it or HardwareCockpit can read or write a wrong value. HardwareCockpit itself only reads. This has not been checked on this board.";
const AF_RISK: &str = "HardwareCockpit asks for the speed through a firmware method whose code nobody has checked on this model. On the one model checked, the same method sets a value for other IDs or hands the call to the firmware’s system management mode. HardwareCockpit asks only fixed fan IDs and sets nothing itself. What this firmware does with them has not been checked.";
const SMU_RISK: &str = "To read the table, HardwareCockpit sends the processor’s management unit a command with every reading – through a mailbox that tuning programs use as well. HardwareCockpit takes the shared lock for it and sends only the fixed commands that ask for the table. A program that does not take the lock can come in between: then its command runs with HardwareCockpit’s arguments, or HardwareCockpit’s with its own. Which value sits where in the table has not been published by AMD; this has not been checked on this processor.";
/// Until when a stop holds (`af_state`, `smu_state`).
const AF_UNTIL: &str = "until the switch is turned off and on again or the service restarts";
const AF_UNTIL_LISTED: &str = "until the service restarts";
const SMU_UNTIL: &str = "until the switch is turned off and on again or the service restarts";
/// What goes to the Windows event log (`event_log_hint`): the hint's
/// examples behind a lead-in of this program's - examples, not a list the
/// next event makes untrue (decided on 2026-11-15) -, then the hint's last
/// two sentences.
const EVENT_LOG_WHAT: &str = "Only the few events an administrator needs to know about go there – such as a service that does not start, an emergency rule that takes hold and ends again, a hand-back that failed, an unreadable configuration or a crash in the service.";
const EVENT_LOG_REST: &str = "Everything else stays in the log file only.";
const EVENT_LOG_ALWAYS: &str = "Even when it is off, what an administrator must be able to find goes there – such as the report of a crash, hardware access blocked, a second run of the service.";
/// Why nothing may write to an output before somebody agreed
/// (`calibration_refusal`, `no_consent`), and the command that agrees.
const CONSENT_REFUSED: &str = "This output's chip is written through its embedded controller, and nobody has agreed to its takeover yet – first  hwcockpit consent <chip>.";
/// Why a calibration or an identification is refused for an output that
/// waits for a consent of its own (`calibration_refusal`, `uncheckable`,
/// ADR-0252), and the commands for the two ways out.
const UNCHECKABLE_REFUSED: &str = "This chip has not been checked on any device, and this output cannot be checked beforehand (pump or no speed signal) – until somebody agrees to its takeover, it is neither calibrated nor identified. First  hwcockpit consent <chip> <output>, or  hwcockpit prove  on a fan output of the chip.";
/// Why nothing is measured while everything is with the BIOS
/// (`calibration_refusal`, `released`), with the window named.
const RELEASED_REFUSED: &str = "Everything is with the BIOS right now (“Everything to the BIOS” in the window). “Resume control” there first, then try again.";
/// The proof's refusals (`proof_refused`).
const PROOF_NO_CHIP: &str = "This output belongs to no mainboard chip – what is proven is a chip.";
const PROOF_DRIVEN: &str = "A profile is controlling this output right now. The proof run watches the board take it back – set it to BIOS in the profile first.";
const PROOF_FOREIGN: &str =
    "Another program is writing to this output right now – nothing can be proven like that.";
const PROOF_PUMP_RUNS_HIGH: &str = "A pump is only ever driven upwards, and this one is already running high. Prove the chip on another output.";
const PROOF_NOT_READY: &str =
    "The service does not have its readings together yet – try again in a moment.";
const PROOF_DRIVEN_DEVICE: &str = "A profile is controlling this output right now. The proof run watches the device take it back – set it to “device” in the profile first.";
const PROOF_PUMP_RUNS_HIGH_DEVICE: &str = "A pump is only ever driven upwards, and this one is already running high. Prove the device on another output.";
/// What a passed proof means (`proof_passed_why`, `proof_passed_why_device`).
const PROOF_PASSED_WHY: &str = "On this computer, writing to this chip is proven now: no mark “Chip unchecked”, and its outputs are controlled without a calibration.";
const PROOF_PASSED_WHY_DEVICE: &str = "On this computer, writing to this device is proven now: no mark “Device unchecked”, and HardwareCockpit controls its outputs as the profile asks.";
/// No supported chip.
const NO_CHIP: &str =
    "No supported chip detected – without one, the board’s fans stay with the BIOS.";

/// "Possible: …" for the words a place takes.
fn possible(words: &[&str]) -> String {
    format!("Possible: {}", listed(words))
}

/// A list in words: "A", "A and B", "A, B and C".
fn listed(items: &[&str]) -> String {
    match items {
        [] => String::new(),
        [one] => (*one).to_owned(),
        [rest @ .., last] => format!("{} and {last}", rest.join(", ")),
    }
}

/// A switch's state.
fn on_off(on: bool) -> &'static str {
    if on { "on" } else { "off" }
}

/// Who regulates an output while HardwareCockpit does not (`keeper_of`).
fn keeper_of(control: &str) -> &'static str {
    if of_the_board(control) {
        "BIOS"
    } else {
        "device"
    }
}

/// A moment as this machine's clock reads it, Britain's way: "12/11/2026,
/// 07:06". In UTC, and said so, where the clock cannot be asked.
fn moment(seconds: u64) -> String {
    let ms = seconds.saturating_mul(1000);
    hwcockpit_platform::local_moment(ms).map_or_else(
        || utc_moment(ms),
        |local| {
            format!(
                "{:02}/{:02}/{:04}, {:02}:{:02}",
                local.day, local.month, local.year, local.hour, local.minute
            )
        },
    )
}

fn rights(rights: &[Right]) -> String {
    if rights.is_empty() {
        return "no rights".to_owned();
    }
    let named: Vec<&str> = rights
        .iter()
        .map(|right| match right {
            Right::Read => "Read",
            Right::Operate => "Operate",
            Right::Manage => "Manage",
            Right::Unknown => "unknown right",
        })
        .collect();
    named.join(", ")
}

fn regulating(status: &SystemStatus) -> String {
    if status.emergency {
        return "Emergency rule active – all controlled fans run at 100 % or are back with their device".to_owned();
    }
    if status.regulating {
        return "controlling".to_owned();
    }
    match status.holding.as_deref() {
        None => "halted",
        Some("starting") => "starting",
        Some("no_writable_control") => "readings only – no output enabled",
        Some("no_control") => "readings only – this machine reports no output",
        Some("nothing_assigned") => "readings only – no output has a curve assigned",
        Some("emergency_unarmed") => "readings only – the emergency rule has no source",
        Some("unguarded") => "readings only – a safeguard of the service is missing",
        Some("data_directory_unsafe") => "readings only – the data folder is not secured",
        Some("state_unreadable") => "readings only – the saved hardware state is unreadable",
        Some("emergency_source_lost") => {
            "handed back to the BIOS – the emergency rule has no reading"
        }
        Some("released") => "handed to the BIOS",
        Some(other) => other,
    }
    .to_owned()
}

fn undriveable(controls: &[String]) -> String {
    format!(
        "{} - the writes kept failing; handed back to the BIOS or at full speed, and controlled \
         again only once reclaimed",
        controls.join(", ")
    )
}

fn config_sealed(status: &SystemStatus) -> Option<String> {
    let code = status.config_sealed.as_deref()?;
    if code == "too_new"
        && let Some(too_new) = &status.config_too_new
    {
        let way = too_new.kept.map_or_else(
            || {
                "There is no version from before the change – install the newer version again."
                    .to_owned()
            },
            |kept| {
                format!(
                    "The version of {} from before the change is among the saved versions \
                     (hwcockpit config backups). What was changed since is not in it.",
                    moment(kept)
                )
            },
        );
        return Some(format!(
            "Configuration of a newer version – This configuration comes from a newer HardwareCockpit \
             version (format {}); this version knows format {}. Nothing is damaged: the file \
             stays as it is, and nothing is controlled. {way}",
            too_new.found, too_new.known
        ));
    }
    Some(
        "Configuration unreadable – The service cannot read config.json and leaves the file as \
         it is – nothing is overwritten and nothing is controlled. hwcockpit config backups lists \
         the saved versions; hwcockpit config reload reads a repaired file again (both with the \
         “Manage” right)."
            .to_owned(),
    )
}

fn bus_busy(prefixes: &[String]) -> String {
    format!(
        "Another program is holding access to {}. HardwareCockpit waits instead of cutting in: the \
         readings there are missing, and HardwareCockpit drives the fans connected there again only \
         once access is free. Close the program that is holding it.",
        prefixes.join(", ")
    )
}

fn driver(driver: &DriverInfo) -> String {
    if driver.usable {
        return match &driver.version {
            Some(version) => format!("PawnIO {version}"),
            None => "PawnIO present".to_owned(),
        };
    }
    match &driver.problem {
        Some(problem) => format!("not available ({problem})"),
        None => "not available".to_owned(),
    }
}

fn windows(windows: &WindowsInfo) -> String {
    let update = windows
        .display_version
        .as_deref()
        .map_or_else(String::new, |update| format!(" {update}"));
    let revision = windows
        .revision
        .map_or_else(String::new, |revision| format!(".{revision}"));
    let mut parts = vec![format!(
        "{}{update} (Build {}{revision})",
        windows.name, windows.build
    )];
    match windows.firmware.as_str() {
        "uefi" => parts.push("UEFI".to_owned()),
        "bios" => parts.push("BIOS".to_owned()),
        _ => {}
    }
    if let Some(on) = windows.secure_boot {
        parts.push(format!("Secure Boot {}", on_off(on)));
    }
    if let Some(on) = windows.memory_integrity {
        parts.push(format!("Memory integrity {}", on_off(on)));
    }
    parts.join(", ")
}

fn warning(code: &str) -> String {
    match code {
        "driver_unavailable" => {
            "The kernel driver is not available – motherboard sensors are missing.".to_owned()
        }
        "driver_outdated" => "The kernel driver is too old – motherboard sensors are missing. \
             Renew with:  hwcockpit driver install"
            .to_owned(),
        "driver_untrusted" => "The kernel driver's library carries no valid signature – \
             motherboard sensors are missing. Set it up again with:  hwcockpit driver install"
            .to_owned(),
        "driver_certificate_new" => "PawnIO is signed with a certificate this version of \
             HardwareCockpit does not know yet – motherboard sensors are missing. Remedy: update \
             HardwareCockpit."
            .to_owned(),
        "driver_library_outdated" => "The kernel driver's library is too old – motherboard \
             sensors are missing. Renew with:  hwcockpit driver install"
            .to_owned(),
        "driver_too_new" => "The kernel driver is too new – motherboard sensors are missing. \
             Remedy: update HardwareCockpit."
            .to_owned(),
        "no_mainboard_chip" => "No supported motherboard chip was detected.".to_owned(),
        "emergency_unarmed" => "The emergency rule has no source – HardwareCockpit does not take over \
             any fan. The processor’s temperature cannot be read."
            .to_owned(),
        "unguarded" => "A safeguard of the service has not started – HardwareCockpit does not take \
             over any fan. It is the watchdog or the message before standby, at start-up; the \
             service’s log says why."
            .to_owned(),
        "data_directory_unsafe" => "The service's data folder could not be secured – HardwareCockpit \
             does not take over any fan. Another account created or redirected \
             %ProgramData%\\HardwareCockpit; an administrator removes what is in the way and restarts \
             the service. The Windows event log has an entry about it."
            .to_owned(),
        other => other.to_owned(),
    }
}

fn reason(code: &str, duty: Option<f32>, control: &str) -> String {
    let keeper = keeper_of(control);
    match code {
        "curve" => "Curve".to_owned(),
        "manual" => "Fixed value".to_owned(),
        "blind" => match duty {
            None => format!("Sensor failed – controlled by the {keeper}"),
            Some(duty) => format!("Sensor failed – fixed value {duty:.0} %"),
        },
        "implausible" => match duty {
            None => format!("Sensor implausible – controlled by the {keeper}"),
            Some(duty) => format!("Sensor implausible – fixed value {duty:.0} %"),
        },
        "hardware" => format!("Controlled by the {keeper}"),
        "emergency" => "Emergency".to_owned(),
        "calibration" => "Calibration".to_owned(),
        "foreign" => format!("written by another program – handed back to the {keeper}"),
        // ADR-0272.
        "foreign_unreturned" => {
            format!("written by another program – not handed back to the {keeper}")
        }
        "undriveable" => match duty {
            None => "not controllable".to_owned(),
            Some(_) => "not controllable – full speed".to_owned(),
        },
        // Reached by neither the hand-back nor full speed (found on
        // 2026-11-20).
        "undriveable_unreached" => "not controllable – not reached".to_owned(),
        "source_lost" => match duty {
            None => format!("Emergency rule without a reading – controlled by the {keeper}"),
            Some(_) => "Emergency rule without a reading – full speed".to_owned(),
        },
        "all_full" => "100 % on request".to_owned(),
        // ADR-0255.
        "stall_full" => match duty {
            None => format!("Pump or CPU fan at a standstill – controlled by the {keeper}"),
            Some(_) => "Pump or CPU fan at a standstill – full speed".to_owned(),
        },
        other => other.to_owned(),
    }
}

fn proof_refused(reason: &str, control: Option<&str>) -> Option<&'static str> {
    if control.is_some_and(of_a_device) {
        match reason {
            "driven" => return Some(PROOF_DRIVEN_DEVICE),
            "pump_runs_high" => return Some(PROOF_PUMP_RUNS_HIGH_DEVICE),
            _ => {}
        }
    }
    match reason {
        "no_chip" => Some(PROOF_NO_CHIP),
        "driven" => Some(PROOF_DRIVEN),
        "foreign" => Some(PROOF_FOREIGN),
        "pump_runs_high" => Some(PROOF_PUMP_RUNS_HIGH),
        "not_ready" => Some(PROOF_NOT_READY),
        _ => None,
    }
}

fn proof_part(code: &str, control: &str) -> Option<&'static str> {
    if of_a_device(control) {
        match code {
            "before" => return Some("The device controls the output – HardwareCockpit watches."),
            // ADR-0254, as the German says it.
            "handing_back" => {
                return Some(
                    "Handed back – the device gets back what it held before (a channel of the \
                     Arctic fan controller that stood below 50 %: 50 %).",
                );
            }
            "returning" => return Some("The device controls it again – the speed has to return."),
            _ => {}
        }
    }
    match code {
        "before" => Some("The board controls the output – HardwareCockpit watches."),
        "driven" => Some("Taken over and driven – the speed has to follow clearly."),
        "handing_back" => Some("Handed back – every saved byte is being checked."),
        "returning" => Some("The board controls it again – the speed has to return."),
        _ => None,
    }
}

fn proof_passed(before: f32, driven: f32, after: f32, control: &str) -> String {
    let handed_back = if of_a_device(control) {
        "handed back to the device"
    } else {
        "every byte back"
    };
    format!("{before:.0} -> {driven:.0} rpm, {handed_back}, back at {after:.0} rpm.")
}

fn proof_passed_why(control: &str) -> &'static str {
    if of_a_device(control) {
        PROOF_PASSED_WHY_DEVICE
    } else {
        PROOF_PASSED_WHY
    }
}

fn proof_problem(code: &str, control: &str) -> String {
    if of_a_device(control) {
        let said = match code {
            "did_not_move" => Some(
                "The speed did not clearly follow the output, or went the wrong way. The device \
                 stays unchecked.",
            ),
            "not_as_found" => Some(
                "After the hand-back, the device did not hold again what it held before (a \
                 channel of the Arctic fan controller that stood below 50 %: 50 %). The device \
                 stays unchecked – the record helps the project.",
            ),
            "did_not_return" => Some(
                "After the hand-back the speed did not return – the device apparently did not \
                 take the output back. The device stays unchecked.",
            ),
            _ => None,
        };
        if let Some(said) = said {
            return said.to_owned();
        }
    }
    match code {
        "did_not_move" => "The speed did not clearly follow the output, or went the wrong way. \
                           The chip stays unchecked."
            .to_owned(),
        "not_as_found" => "After the hand-back, not every saved byte was back in its register. \
                           The chip stays unchecked – the record helps the project."
            .to_owned(),
        "did_not_return" => "After the hand-back the speed did not return – the board \
                             apparently did not take the output back. The chip stays unchecked."
            .to_owned(),
        "not_stored" => "Passed, but the proof could not be stored – the mark stays.".to_owned(),
        other => calibration_problem(other),
    }
}

/// The window's sentences (`calibration_problem`), but for a lease that ran
/// out, which here is this program's session and not the window.
fn calibration_problem(code: &str) -> String {
    match code {
        "cancelled" => "Cancelled.".to_owned(),
        "lease_expired" => {
            "The session did not check in with the service for more than 10 s.".to_owned()
        }
        "disconnected" => CONNECTION_DROPPED.to_owned(),
        "no_speed_reading" => {
            "The speed sensor delivers no reading – without it nothing can be measured.".to_owned()
        }
        "never_turned" => {
            "The fan did not turn even at 100 %. Is the right speed sensor chosen?".to_owned()
        }
        "emergency" => {
            "The emergency rule tripped – a machine at its limit is not calibrated.".to_owned()
        }
        "source_lost" => "The emergency rule has had no reading for 30 seconds – without it as \
             a safeguard nothing is measured."
            .to_owned(),
        "stall_full" => "An output with the role pump or CPU stands still although it is being \
             driven – while every fan runs at full speed for it, nothing is measured."
            .to_owned(),
        "out_of_budget" => "The measurement took too long.".to_owned(),
        "does_not_follow" => "The speed did not follow the output – hardly faster at 100 % than \
             at the bottom. The output does not seem to drive this fan, and HardwareCockpit does not \
             regulate it."
            .to_owned(),
        "write_failed" => "The output could not be written.".to_owned(),
        "not_stored" => "Measured, but the result could not be saved.".to_owned(),
        "machine_woke" => "The computer was asleep in between.".to_owned(),
        "rescanned" => "The hardware was detected again in between.".to_owned(),
        "stopping" => "The service was stopped.".to_owned(),
        "lost" => "The service lost track of the measurement and ended it.".to_owned(),
        other => other.to_owned(),
    }
}

fn processor(processor: &ProcessorInfo) -> String {
    let limit = match (
        processor.tj_max_celsius,
        processor.tcc_offset_kelvin,
        processor.throttle_celsius,
    ) {
        (Some(tj_max), Some(offset), Some(throttle)) if offset > 0.0 => {
            format!(
                "TjMax {tj_max:.0} °C, TCC offset {offset:.0} K, throttle point {throttle:.0} °C"
            )
        }
        (Some(tj_max), _, _) => format!("TjMax {tj_max:.0} °C"),
        _ => "limit not reported".to_owned(),
    };
    format!("{} ({}; {limit})", processor.brand, processor.sensor)
}

/// The window's `rule_handover`, with this program's basis in brackets.
fn emergency(rule: &EmergencyInfo) -> String {
    let set = rule.by_itself.as_ref().map_or_else(
        || "set".to_owned(),
        |given| format!("set; by itself at {:.0} °C", given.enter_celsius),
    );
    let basis = match rule.basis.as_str() {
        "throttle" => "the CPU’s throttle point",
        "near_limit" => "5 °C below the CPU’s limit",
        "stated" => "limit stated by AMD for this model",
        "assumed" => "assumed, the CPU reports no limit",
        "set" => set.as_str(),
        "simulator" => "simulator",
        other => other,
    };
    let hold = if rule.hold_s <= 0.0 {
        "immediately".to_owned()
    } else {
        format!("after {:.0} s", rule.hold_s)
    };
    format!(
        "Takes over at {:.0} °C {hold}, hands back below {:.0} °C ({basis})",
        rule.enter_celsius, rule.exit_celsius
    )
}

fn rule(rule: &EmergencyInfo, status: &SystemStatus) -> String {
    let thresholds = emergency(rule);
    if status.holds_and_moves_nothing() {
        format!("{RULE_HOLDS_NOTHING}; {thresholds}")
    } else {
        thresholds
    }
}

fn alarm_counts(alarms: &[Alarm]) -> String {
    if alarms.is_empty() {
        return "none".to_owned();
    }
    let waiting = alarms.iter().filter(|alarm| unacknowledged(alarm)).count();
    let open = alarms
        .iter()
        .filter(|alarm| active(alarm) && !unacknowledged(alarm))
        .count();
    let counted = |number: usize| count(number, "alarm", "alarms", "");
    let mut said = Vec::new();
    if waiting > 0 {
        said.push(format!("{} – not yet acknowledged", counted(waiting)));
    }
    if open > 0 {
        said.push(format!(
            "{} open – acknowledged, but still active",
            counted(open)
        ));
    }
    said.join("; ")
}

fn alarm(alarm: &Alarm, now: u64) -> String {
    let priority = match alarm.priority.as_str() {
        "high" => "HIGH".to_owned(),
        "medium" => "MEDIUM".to_owned(),
        other => other.to_uppercase(),
    };
    let source = alarm.source.as_deref().filter(|source| !source.is_empty());
    let after = |title: &str| match source {
        Some(source) => format!("{title} ({source})"),
        None => title.to_owned(),
    };
    let what = match (alarm.code.as_str(), source) {
        ("emergency", _) => {
            after("Emergency – all controlled fans at 100 % or back with their device")
        }
        ("pump_stopped", Some(output)) => format!("Pump “{output}” at a standstill"),
        ("pump_stopped", None) => "Pump at a standstill".to_owned(),
        ("fan_stopped", Some(output)) => format!("Fan “{output}” at a standstill"),
        ("fan_stopped", None) => "Fan at a standstill".to_owned(),
        ("emergency_source_lost", _) => after("Emergency rule without a reading"),
        ("sensor_failed", Some(output)) => format!("Curve of “{output}” without a reading"),
        ("sensor_failed", None) => "Curve without a reading".to_owned(),
        ("foreign_writer", Some(output)) => format!("Another program is controlling “{output}”"),
        ("foreign_writer", None) => "Another program is controlling an output".to_owned(),
        ("bus_held", Some(source)) => format!("Access to “{source}” blocked"),
        ("bus_held", None) => "Hardware access blocked".to_owned(),
        ("control_undriveable", Some(output)) => format!("Output “{output}” not controllable"),
        ("control_undriveable", None) => "Output not controllable".to_owned(),
        ("state_unreadable", _) => after("Saved hardware state unreadable"),
        (other, _) => after(other),
    };
    let ago = |at: u64| duration(now.saturating_sub(at) / 1000);
    let when = match alarm.cleared {
        Some(cleared) if !active(alarm) => format!("cleared {} ago", ago(cleared)),
        _ if !active(alarm) => "cleared".to_owned(),
        _ => format!("for {}", ago(alarm.since)),
    };
    let state = match alarm.state.as_str() {
        "active_unacknowledged" | "cleared_unacknowledged" => "not acknowledged",
        "active_acknowledged" => "acknowledged",
        other => other,
    };
    format!("{priority} – {what}, {when}, {state}")
}

fn contents(config: &Config) -> String {
    let active = match config.active() {
        Some(profile) => format!("active: {}", profile.name),
        None => "no profile active".to_owned(),
    };
    format!(
        "{}, {}, {}, {active}",
        count(config.profiles.len(), "profile", "profiles", "no profile"),
        count(config.curves.len(), "curve", "curves", "no curve"),
        count(
            config.sensors.custom.len(),
            "custom sensor",
            "custom sensors",
            "no custom sensors"
        ),
    )
}

/// The window's `newer_file`, with and without the numbers.
fn too_new(versions: Option<(u32, u32)>) -> String {
    match versions {
        Some((found, supported)) => format!(
            "The file comes from a newer version of HardwareCockpit (format {found}, this version knows \
             up to {supported}). Update HardwareCockpit to import it."
        ),
        None => "The file comes from a newer version of HardwareCockpit. Update HardwareCockpit to import it."
            .to_owned(),
    }
}

fn refusal(error: &RpcError) -> String {
    let field = |name: &str| {
        error
            .data
            .as_ref()
            .and_then(|data| data.get(name))
            .and_then(serde_json::Value::as_str)
    };
    if error.message == "unsupported" {
        let said = match field("reason") {
            Some("pump") => Some(
                "A pump is not calibrated: the measurement runs down to a standstill, and a pump \
                 must not stand still.",
            ),
            Some("pump_not_ruled_out") => Some(
                "HardwareCockpit does not know what is connected to this header. The measurement runs \
                 the output down to a standstill – that would harm a pump.",
            ),
            Some("emergency_unarmed") => Some(
                "Without an emergency rule HardwareCockpit drives no fan – the processor's temperature \
                 cannot be read.",
            ),
            Some("unguarded") => Some(
                "Without the watchdog and the standby message HardwareCockpit drives no fan – one of \
                 the two did not start at start-up.",
            ),
            Some("data_directory_unsafe") => Some(
                "Without a secured data folder HardwareCockpit drives no fan – the state before the \
                 takeover could not be saved safely.",
            ),
            Some("state_unreadable") => Some(
                "The saved hardware state is unreadable – HardwareCockpit drives no fan in this run.",
            ),
            Some("no_speed_sensor") => {
                Some("This machine reports no speed sensor – there is nothing that could follow.")
            }
            Some("not_writable") => Some("This build may only read this output, not drive it."),
            Some("no_consent") => Some(CONSENT_REFUSED),
            Some("uncheckable") => Some(UNCHECKABLE_REFUSED),
            Some("unproven") => Some(UNPROVEN_REFUSED),
            Some("card") => Some(CARD_REFUSED),
            Some("released") => Some(RELEASED_REFUSED),
            Some(reason) => proof_refused(reason, field("control")),
            None => None,
        };
        if let Some(said) = said {
            return said.to_owned();
        }
    }
    if error.message == "busy"
        && let Some(running) = field("calibrating")
    {
        return format!(
            "A calibration or detection is running on {running} right now. Only one fan is \
             driven at a time."
        );
    }
    let named = match error.message.as_str() {
        "unauthorized" => "The right for it is missing.".to_owned(),
        "method_not_found" => "This service does not know the command.".to_owned(),
        "protocol_mismatch" => {
            "The service and the command line speak different protocol versions.".to_owned()
        }
        "invalid_params" => "The details given do not fit.".to_owned(),
        "not_found" => "Not found.".to_owned(),
        "unsupported" => "This service cannot do that here.".to_owned(),
        "busy" => "A calibration or detection is already running. Only one fan is driven at a \
                   time."
            .to_owned(),
        "validation_failed" => "The configuration is not valid.".to_owned(),
        "conflict" => "The configuration was changed somewhere else in the meantime.".to_owned(),
        other => other.to_owned(),
    };
    match &error.data {
        Some(data) => format!("{named} ({data})"),
        None => named,
    }
}

/// The window's receipt (`imported`, `imported_kept`).
fn imported(kept: &[String]) -> String {
    let named: Vec<&str> = kept
        .iter()
        .map(|path| match path.as_str() {
            "general.log_level" => "the log level",
            "general.event_log" => "the Windows event log",
            "general.embedded_controller" => "reading the embedded controller",
            "general.smu_table" => "reading the SMU table",
            "general.asus_firmware_fans" => "reading the fans through the ASUS firmware",
            "safety" => "the emergency rule's thresholds",
            "security" => "the accounts approved to operate",
            "controls.role" => "the role “Pump”",
            "controls.pump_ruled_out" => "the statements that no pump is connected",
            "controls.zero_rpm_allowed" => "which outputs may stand still",
            other => other,
        })
        .collect();
    let what = match named.as_slice() {
        [] => "Exactly what is in the file now applies.".to_owned(),
        [one] => {
            format!("Except for {one}: it stayed as it was – changing it needs the “Manage” right.")
        }
        several => format!(
            "Stayed as they were, because the “Manage” right is missing: {}.",
            several.join(", ")
        ),
    };
    format!("Configuration imported. {what}")
}

fn log_level(level: LogLevel) -> &'static str {
    match level {
        LogLevel::Error => "Error",
        LogLevel::Warn => "Warning",
        LogLevel::Info => "Info",
        LogLevel::Debug => "Verbose",
    }
}

fn ec_state(state: &str, reason: Option<&str>) -> String {
    match (state, reason) {
        ("off", _) => "Off – HardwareCockpit does not address the embedded controller.".to_owned(),
        ("reading", _) => "On – the sensors are read.".to_owned(),
        ("no_driver", _) => "On, but not readable: the PawnIO driver or its module for the embedded controller is not available.".to_owned(),
        ("stopped", Some("bank_not_restored")) => "Stopped: HardwareCockpit could not set the embedded controller’s register bank back and no longer addresses it until the switch is turned off and on again or the service restarts.".to_owned(),
        ("stopped", _) => "Stopped: the embedded controller did not answer several times. HardwareCockpit no longer addresses it until the switch is turned off and on again or the service restarts.".to_owned(),
        ("unlisted", _) => "No layout of the embedded controller is known for this board – HardwareCockpit never addresses it.".to_owned(),
        (other, _) => other.to_owned(),
    }
}

fn af_state(state: &str, reason: Option<&str>, listed: bool) -> String {
    let until = if listed { AF_UNTIL_LISTED } else { AF_UNTIL };
    match (state, reason) {
        ("off", _) => "Off – HardwareCockpit does not ask the firmware for the fans.".to_owned(),
        ("reading", _) => "On – the fans are read.".to_owned(),
        ("stopped", Some("failed")) => format!(
            "Stopped: the firmware refused the query several times. HardwareCockpit no longer asks it {until}."
        ),
        ("stopped", _) => format!(
            "Stopped: the firmware did not answer in time several times. HardwareCockpit no longer asks it {until}."
        ),
        ("no_interface", Some("no_class")) => {
            "This firmware offers no interface for the fans – HardwareCockpit asks nothing.".to_owned()
        }
        ("no_interface", Some("no_instance")) => {
            "The firmware’s interface belongs to another device here – HardwareCockpit asks nothing."
                .to_owned()
        }
        ("no_interface", Some("access_denied")) => {
            "The firmware’s interface could not be opened: Windows denied access.".to_owned()
        }
        ("no_interface", _) => {
            "The firmware’s interface could not be opened – HardwareCockpit asks nothing.".to_owned()
        }
        ("unlisted", _) => {
            "Not an ASUS machine – HardwareCockpit never asks the firmware for the fans.".to_owned()
        }
        (other, _) => other.to_owned(),
    }
}

fn smu_state(state: &str, reason: Option<&str>) -> String {
    match (state, reason) {
        ("off", _) => "Off – HardwareCockpit sends the SMU nothing.".to_owned(),
        ("reading", _) => "On – the table is read.".to_owned(),
        ("unknown_version", _) => format!(
            "On, but not read: HardwareCockpit does not know the layout of this version of the table. HardwareCockpit sends the SMU nothing more {SMU_UNTIL}."
        ),
        ("implausible", Some("memory_speed_unknown")) => "On, but discarded: the firmware names no single speed for the memory modules. Without it there is no checking whether the table is laid out as HardwareCockpit assumes – none of it is shown.".to_owned(),
        ("implausible", _) => "On, but discarded: the memory clock in the table is not half the speed the firmware names for the memory modules. The table is laid out differently from what HardwareCockpit assumes – none of it is shown.".to_owned(),
        ("no_driver", _) => "On, but not readable: the PawnIO driver or its module for the SMU is not available.".to_owned(),
        ("stopped", Some("code_name")) => format!(
            "Stopped: the SMU’s module takes the processor for another one. HardwareCockpit sends the SMU nothing {SMU_UNTIL}."
        ),
        ("stopped", Some("version_moved")) => format!(
            "Stopped: the table changed its version while running. HardwareCockpit sends the SMU nothing more {SMU_UNTIL}."
        ),
        ("stopped", _) => format!(
            "Stopped: the table could not be read several times. HardwareCockpit sends the SMU nothing more {SMU_UNTIL}."
        ),
        ("unlisted", _) => "No layout of the SMU table is known for this processor – HardwareCockpit never asks the SMU.".to_owned(),
        (other, _) => other.to_owned(),
    }
}

fn graphics(graphics: &GraphicsInfo) -> String {
    let mut read = vec![format!("{} engines", graphics.sensors.engines.len())];
    read.push("memory".to_owned());
    if graphics.sensors.power.is_some() {
        read.push("power".to_owned());
    }
    if graphics.sensors.clock.is_some() {
        read.push("clock".to_owned());
    }
    if graphics.sensors.temperature.is_some() {
        read.push("temperature".to_owned());
    }
    if graphics.sensors.voltage.is_some() {
        read.push("voltage".to_owned());
    }
    let pci = graphics
        .pci
        .as_deref()
        .map(|pci| format!("{pci}; "))
        .unwrap_or_default();
    format!("{} ({pci}{})", graphics.name, read.join(", "))
}

/// The lines of `hwcockpit help`. The command words are the same in every
/// language; what is said of them is English.
fn usage() -> Vec<String> {
    let mut lines: Vec<String> = [
        "HardwareCockpit – command line",
        "",
        "Usage: hwcockpit-cli <command> [arguments]",
        "",
        "Commands:",
        "  status     Show what the service is doing",
        "  sensors    Read every sensor once",
        "  sensors refresh",
        "             Detect the hardware again, as after waking up (right “Operate”)",
        "  watch      Show the readings as they come (Ctrl+C ends)",
        "  config     Print the configuration as JSON",
        "  config export <file>",
        "             Write the configuration to a file",
        "  config import <file> [--accept-warnings]",
        "             Take a file as the whole configuration (applies at once)",
        "  config check <file>",
        "             Check whether a file would be taken, without saving it",
        "  config reload",
        "             Have the service read its configuration file again (right “Manage”)",
        "  config backups",
        "             List the saved versions of the configuration (right “Manage”)",
        "  history export <file> [prefix]",
        "             Write the recorded hour as CSV, only sensors that begin so",
        "  report [<file>]",
        "             Write the service’s hardware report to a file (right “Operate”)",
        "  report --detailed [--load] [--firmware] [--registers] [--seconds <N>] [<file>]",
        "             Detailed report: measures for a minute, two with --load, also without",
        "             the service running (administrator rights; --load makes the fans loud,",
        "             --firmware asks the processor’s SMU, --registers reads the memory controller)",
    ]
    .map(str::to_owned)
    .to_vec();
    lines.extend([
        "  calibrate <output> [--tachometer <sensor>]".to_owned(),
        format!("             {CALIBRATE_TITLE} and save the result (Ctrl+C cancels)"),
        "  identify <output>".to_owned(),
    ]);
    lines.extend(
        [
            "             Find out which speed sensor the fan is connected to",
            "  consent <chip> [<output>]",
            "             Agree to the first takeover of a chip behind an EC window, or to that of an output that cannot be checked beforehand (right “Manage”)",
            "  external [list]",
            "             Programs that deliver sensors of their own: allowed and waiting",
            "  external allow|deny|revoke <ID>",
            "             Allow a program, deny its request or take it back",
            "  floor <output> pump off|no-pump|may-stand|minimum <percent>|stop <percent|none>",
            "             Set one limit of an output; lowering it takes the right “Manage”",
        ]
        .map(str::to_owned),
    );
    lines.push("  prove <output> [--tachometer <sensor>]".to_owned());
    lines.extend(
        [
            "             Prove writing the chip on this computer; a first proof takes the right \
             “Manage” (Ctrl+C cancels)",
            "  full-speed",
            "             All fans at 100 % where the saved hardware state is unreadable \
             (right “Manage”)",
            "  log-level [error|warn|info|debug]",
            "             Show or change the service’s log level (changing: elevated)",
            "  event-log [on|off]",
            "             Important events to the Windows event log (default: off)",
            "  embedded-controller [on|off]",
            "             Read the embedded controller’s sensors, on known boards (default: off)",
            "  smu-table [on|off]",
            "             Read the processor’s SMU table, on known AMD processors (default: off)",
            "  asus-fans [on|off]",
            "             Read the fans through the ASUS firmware, on notebooks not listed (default: off)",
            "  service stop|start|restart",
            "             Stop, start or restart the service (administrator rights)",
            "  service start-type automatic|manual|disabled",
            "             Set how the service starts (administrator rights)",
            "  driver install",
            "             Install the PawnIO driver it comes with, restart the service (administrator rights)",
            "  window show|hide",
            "             Open the window or close it to the notification area",
            "  version [--plain]",
            "             Print the versions and the build; --plain only this build, for programs",
            "",
            "Language: as set in the window; for one call HWCOCKPIT_LANG=de or en",
            "",
            "What HardwareCockpit can do to the hardware: in the window, under \"Info\"",
            "",
            "Exit codes: 0 fine, 1 failure, 2 usage, 3 service unreachable, \
             4 computer restart needed, 5 driver setup not the one that came with HardwareCockpit, \
             6 another run of the service controls the fans, 7 right missing, \
             8 changed meanwhile, 9 unknown output, 10 value refused",
        ]
        .map(str::to_owned),
    );
    lines
}

fn detailed_ended(ended: Ended, waited: &str, out: &Path, left: bool) -> Vec<String> {
    match ended {
        Ended::Written => vec![format!("Detailed report written: {}", out.display())],
        Ended::Declined => vec!["Windows’ prompt was declined. Nothing ran.".to_owned()],
        Ended::NoFile => vec![
            "The service’s program ended without an error and wrote no report.".to_owned(),
            "Does it not know the detailed report yet? It has to be of the same version as this \
             command line."
                .to_owned(),
        ],
        Ended::Misplaced => vec![
            format!(
                "No report written: the folder of {} leads through a link to another place, and \
                 with administrator rights HardwareCockpit does not write there.",
                out.display()
            ),
            "Name a file in a folder that is not a link.".to_owned(),
        ],
        Ended::Failed(code) => vec![
            format!("The service’s program ended with the code {code}."),
            if left {
                format!("What it wrote until then is in {}.", out.display())
            } else {
                "It wrote no report.".to_owned()
            },
        ],
        Ended::StillRunning => vec![
            format!(
                "The run is not finished after {waited}. It goes on without this command line."
            ),
            format!("Once it is finished, the report is in {}.", out.display()),
        ],
        Ended::NotStarted => vec!["Windows did not start the service’s program.".to_owned()],
    }
}

fn label(label: Label) -> &'static str {
    match label {
        Label::Service => "Service",
        Label::SignedIn => "Signed in as",
        Label::Regulation => "Control",
        Label::Configuration => "Configuration",
        Label::BusBusy => "Bus in use",
        Label::Undriveable => "Not controllable",
        Label::AllFull => "All at 100 %",
        Label::Waiting => "Waiting",
        Label::ProveFirst => "Prove first",
        Label::StandingStill => "Standing still",
        Label::CalibrateFirst => "Calibrate first",
        Label::Profile => "Profile",
        Label::Uptime => "Uptime",
        Label::Cycles => "Cycles",
        Label::Driver => "Driver",
        Label::Windows => "Windows",
        Label::Chips => "Chips",
        Label::Chip => "Chip",
        Label::Processor => "Processor",
        Label::Graphics => "Graphics",
        Label::Rule => "Emergency rule",
        Label::Alarms => "Alarms",
        Label::Alarm => "Alarm",
        Label::Note => "Note",
    }
}

fn needs_right(deed: Deed) -> String {
    let (what, right) = match deed {
        Deed::Backups => ("see the saved versions", "Manage"),
        Deed::Reload => ("reload the configuration file", "Manage"),
        Deed::FullSpeed => ("set all fans to 100 %", "Manage"),
        Deed::LogLevel => ("change the log level", "Manage"),
        Deed::Switch(Switch::EventLog) => ("switch the Windows event log", "Manage"),
        Deed::Switch(Switch::EmbeddedController) => {
            ("switch reading the embedded controller", "Manage")
        }
        Deed::Switch(Switch::SmuTable) => ("switch reading the SMU table", "Manage"),
        Deed::Switch(Switch::AsusFans) => (
            "switch reading the fans through the ASUS firmware",
            "Manage",
        ),
        Deed::Programs => ("decide about programs", "Operate"),
        Deed::Floor => ("take an output’s floor away or lower it", "Manage"),
        Deed::Consent => (
            "agree to the first takeover of a chip behind an EC window",
            "Manage",
        ),
        Deed::OutputConsent => (
            "agree to the takeover of an output that cannot be checked beforehand",
            "Manage",
        ),
        Deed::Prove => (
            "start the first proof run of a chip, a device or a card on this computer",
            "Manage",
        ),
    };
    format!("Only a session with the right “{right}” may {what}.")
}

fn switch_line(switch: Switch, on: bool, standard: bool) -> String {
    let name = match switch {
        Switch::EventLog => "Windows event log",
        Switch::EmbeddedController => "Read the embedded controller",
        Switch::SmuTable => "Read the SMU table",
        Switch::AsusFans => "Read the fans through the ASUS firmware",
    };
    let standard = if standard { " (default)" } else { "" };
    format!("{name}: {}{standard}", on_off(on))
}

impl Words for English {
    fn moment(&self, seconds: u64) -> String {
        moment(seconds)
    }

    fn unknown_command(&self, word: &str) -> String {
        format!("Unknown command: {word}")
    }

    fn unknown_option(&self, flag: &str) -> String {
        format!("Unknown option: {flag}")
    }

    fn unknown_subcommand(&self, word: &str, possible_words: &[&str]) -> String {
        format!("Unknown subcommand: {word}. {}.", possible(possible_words))
    }

    fn unknown_value(&self, word: &str, possible_words: &[&str]) -> String {
        format!("Unknown value: {word}. {}.", possible(possible_words))
    }

    fn unknown_log_level(&self, word: &str, possible_words: &[&str]) -> String {
        format!("Unknown log level: {word}. {}.", possible(possible_words))
    }

    fn unknown_start_type(&self, word: &str, possible_words: &[&str]) -> String {
        format!("Unknown start type: {word}. {}.", possible(possible_words))
    }

    fn unknown_flag(&self, word: &str, possible_words: &[&str]) -> String {
        format!("Unknown flag: {word}. {}.", possible(possible_words))
    }

    fn extra_argument(&self, extra: &str) -> String {
        format!("Extra argument: {extra}")
    }

    fn usage(&self) -> Vec<String> {
        usage()
    }

    fn rights(&self, granted: &[Right]) -> String {
        rights(granted)
    }

    fn needs_right(&self, deed: Deed) -> String {
        needs_right(deed)
    }

    fn then_as_administrator(&self, command: Option<&str>) -> String {
        match command {
            Some(command) => format!(
                "To get it, open the command prompt with “Run as administrator” and repeat the \
                 command there:  {command}"
            ),
            None => "To get it, open the command prompt with “Run as administrator” and repeat \
                     the command."
                .to_owned(),
        }
    }

    fn needs_administrator(&self) -> &'static str {
        "This needs administrator rights."
    }

    fn as_administrator(&self, command: &str) -> String {
        format!(
            "Open the command prompt with “Run as administrator” and repeat the command there:  \
             {command}"
        )
    }

    fn internal_error(&self) -> &'static str {
        "Internal error in the program – please report it with the lines below."
    }

    fn unreachable(&self) -> &'static str {
        UNREACHABLE
    }

    fn unreachable_check(&self) -> &'static str {
        "Is it running? Check with:  sc query HardwareCockpit"
    }

    fn untrusted(&self) -> &'static str {
        "A foreign process answers on the service’s pipe."
    }

    fn untrusted_other(&self, server: u32, service: u32) -> String {
        format!("Process {server} answered; the service runs as {service}.")
    }

    fn untrusted_unregistered(&self) -> &'static str {
        "The service is not registered or is not running, and still\nsomething answers in its name."
    }

    fn untrusted_nothing_sent(&self) -> &'static str {
        "Nothing was sent and nothing believed. Check with:  sc query HardwareCockpit"
    }

    fn timeout(&self, within: Duration) -> String {
        format!("The service did not answer within {within:?}.")
    }

    fn refused_by_service(&self, why: &str) -> String {
        format!("The service refused: {why}")
    }

    fn refusal(&self, error: &RpcError) -> String {
        refusal(error)
    }

    fn connection_dropped(&self) -> &'static str {
        CONNECTION_DROPPED
    }

    fn not_understood(&self) -> &'static str {
        "The service answered something this command line does not understand – are both of the \
         same version?"
    }

    fn changed_elsewhere(&self) -> &'static str {
        CHANGED_ELSEWHERE
    }

    fn label(&self, which: Label) -> &'static str {
        label(which)
    }

    fn connected(&self, service: &str, protocol: u32) -> String {
        format!("connected ({service}, {PROTOCOL_VERSION} {protocol})")
    }

    fn regulating(&self, status: &SystemStatus) -> String {
        regulating(status)
    }

    fn config_sealed(&self, status: &SystemStatus) -> Option<String> {
        config_sealed(status)
    }

    fn bus_busy(&self, prefixes: &[String]) -> String {
        bus_busy(prefixes)
    }

    fn undriveable(&self, controls: &[String]) -> String {
        undriveable(controls)
    }

    fn all_full(&self) -> &'static str {
        ALL_FULL
    }

    fn awaiting_consent(&self, controls: &[String]) -> String {
        format!(
            "{} - {CONSENT_WAITING} (hwcockpit consent {})",
            controls.join(", "),
            chips_of(controls).join(" / ")
        )
    }

    fn uncheckable(&self, controls: &[String]) -> String {
        format!(
            "{} - a pump or no speed signal on a chip that has not been checked on any device: \
             that cannot be checked beforehand. Until somebody agrees to the takeover or “Prove \
             writing” has passed on a fan output of the chip, the board keeps the output. \
             (hwcockpit consent <chip> <output>)",
            controls.join(", ")
        )
    }

    fn unproven(&self, controls: &[String]) -> String {
        format!(
            "{} - {PROVE_FIRST_WHY} (hwcockpit prove <output>)",
            controls.join(", ")
        )
    }

    fn frozen(&self, sources: &[String]) -> String {
        format!(
            "{} - {STILL_WHY}; the curve still follows it",
            sources.join(", ")
        )
    }

    fn unchecked(&self, controls: &[String]) -> String {
        format!(
            "{} - {CALIBRATE_FIRST_WHY} (hwcockpit calibrate <output>)",
            controls.join(", ")
        )
    }

    fn driver(&self, info: &DriverInfo) -> String {
        driver(info)
    }

    fn windows(&self, info: &WindowsInfo) -> String {
        windows(info)
    }

    fn no_chip(&self) -> &'static str {
        NO_CHIP
    }

    fn writable(&self, may: bool) -> &'static str {
        if may { "writing enabled" } else { "read only" }
    }

    fn processor(&self, info: &ProcessorInfo) -> String {
        processor(info)
    }

    fn graphics(&self, info: &GraphicsInfo) -> String {
        graphics(info)
    }

    fn rule(&self, info: &EmergencyInfo, status: &SystemStatus) -> String {
        rule(info, status)
    }

    fn rule_unarmed(&self) -> &'static str {
        RULE_UNARMED
    }

    fn alarm_counts(&self, alarms: &[Alarm]) -> String {
        alarm_counts(alarms)
    }

    fn alarm(&self, one: &Alarm, now: u64) -> String {
        alarm(one, now)
    }

    fn warning(&self, code: &str) -> String {
        warning(code)
    }

    fn no_reading(&self) -> &'static str {
        "The service delivered no reading."
    }

    fn column_id(&self) -> &'static str {
        COLUMN_ID
    }

    fn column_name(&self) -> &'static str {
        COLUMN_NAME
    }

    fn column_value(&self) -> &'static str {
        COLUMN_VALUE
    }

    fn column_duty(&self) -> &'static str {
        COLUMN_DUTY
    }

    fn output(&self) -> &'static str {
        OUTPUT
    }

    fn reason(&self, code: &str, duty: Option<f32>, control: &str) -> String {
        reason(code, duty, control)
    }

    fn stale_legend(&self) -> &'static str {
        STALE_LEGEND
    }

    fn ctrl_c_hard(&self) -> &'static str {
        "Note: Ctrl+C ends this run hard."
    }

    fn cycle(&self) -> &'static str {
        "Cycle"
    }

    fn hardware_changed(&self) -> &'static str {
        "The hardware was detected again – please start once more."
    }

    fn protocol_version(&self) -> &'static str {
        PROTOCOL_VERSION
    }

    fn build(&self, commit: &str, committed: &str) -> String {
        format!("Build {commit} of {committed}")
    }

    fn service_version(&self, server: &str, protocol: u32) -> String {
        format!("Service {server} ({PROTOCOL_VERSION} {protocol})")
    }

    fn service_unreachable_short(&self) -> &'static str {
        "Service not reachable"
    }

    fn rescan_needs_operate(&self, granted: &[Right]) -> String {
        format!(
            "Only a session with the right “Operate” may detect the hardware again; this one has \
             {}.",
            rights(granted)
        )
    }

    fn rescanning(&self) -> String {
        "The hardware is being detected again; the outputs go back to the BIOS for a moment."
            .to_owned()
    }

    fn rescan_late(&self, seconds: u64) -> String {
        format!(
            "The service has not detected the hardware again after {seconds} s. Its log says why."
        )
    }

    fn rescanned(&self, sensors: usize, outputs: usize) -> String {
        format!(
            "Detected: {}, {}.",
            count(sensors, "sensor", "sensors", "no sensor"),
            count(outputs, "output", "outputs", "no output")
        )
    }

    fn came(&self) -> &'static str {
        "new          "
    }

    fn went(&self) -> &'static str {
        "gone         "
    }

    fn same_hardware(&self) -> &'static str {
        "It is the same hardware as before."
    }

    fn which_output(&self) -> String {
        "Which output? The IDs are shown by  hwcockpit sensors".to_owned()
    }

    fn tachometer_missing(&self) -> &'static str {
        "The speed sensor’s ID is missing after --tachometer."
    }

    fn ctrl_c_cancels(&self) -> &'static str {
        "Ctrl+C cancels and hands the fan back."
    }

    fn ctrl_c_hard_fan(&self) -> &'static str {
        "Note: Ctrl+C ends this run hard. The service then hands the fan\n\
         back by itself after 10 s at the most."
    }

    fn cancel_unconfirmed(&self) -> &'static str {
        "The service did not confirm the cancel."
    }

    fn calibrating(&self, control: &str, tachometer: &str) -> String {
        format!("Calibrating {control} (measured by {tachometer}).")
    }

    fn calibration_what(&self) -> &'static str {
        CALIBRATION_WHAT
    }

    fn calibration_loud(&self) -> &'static str {
        CALIBRATION_LOUD
    }

    fn duty_column(&self) -> &'static str {
        "Duty"
    }

    fn speed_column(&self) -> &'static str {
        "Speed"
    }

    fn candidate_named(&self, candidate: &str) -> String {
        format!("No sensor named and none paired – the hardware names {candidate}.")
    }

    fn candidate_used(&self) -> &'static str {
        "It is measured by that one; another with --tachometer <sensor>."
    }

    fn which_tachometer(&self) -> &'static str {
        WHICH_TACHOMETER
    }

    fn name_tachometer(&self) -> &'static str {
        "Name it with --tachometer <sensor>, or pair the output with its sensor\n\
         in the configuration. The IDs are shown by  hwcockpit sensors"
    }

    fn calibration_stored(&self) -> &'static str {
        "Done, and saved in the configuration."
    }

    fn result_start(&self) -> &'static str {
        RESULT_START
    }

    fn result_stop(&self) -> &'static str {
        RESULT_STOP
    }

    fn speed_label(&self) -> &'static str {
        "Speed"
    }

    fn rpm_range(&self, low: u32, high: u32) -> String {
        format!("{low} to {high} rpm")
    }

    fn points_label(&self) -> &'static str {
        "Points measured"
    }

    fn paired_label(&self) -> &'static str {
        "Paired with"
    }

    fn done(&self) -> &'static str {
        "Done."
    }

    fn calibration_failed(&self, problem: Option<&str>) -> String {
        match problem {
            Some(problem) => format!(
                "Calibration ended without a result: {}",
                calibration_problem(problem)
            ),
            None => "Calibration ended without a result.".to_owned(),
        }
    }

    fn handed_back(&self) -> &'static str {
        HANDED_BACK
    }

    fn identify_running(&self, control: &str, high: f32, low: f32, watching: usize) -> String {
        let watching = match watching {
            1 => "the one speed sensor".to_owned(),
            count => format!("{count} speed sensors"),
        };
        format!("{control} now runs at {high:.0} %, then at {low:.0} %; watching {watching}.")
    }

    fn identify_takes(&self) -> &'static str {
        "This takes about 16 seconds. Ctrl+C cancels and hands the fan back."
    }

    fn identify_failed(&self, problem: Option<&str>) -> String {
        match problem {
            Some(problem) => format!(
                "Identification ended without a result: {}",
                calibration_problem(problem)
            ),
            None => "Identification ended without a result.".to_owned(),
        }
    }

    fn identify_none(&self) -> Vec<String> {
        vec![
            NONE_FOLLOWED.to_owned(),
            format!("{NONE_FOLLOWED_ASK} A fan without"),
            "a tach wire, an empty header or a fan on another output all look".to_owned(),
            "the same from here.".to_owned(),
        ]
    }

    fn followed(&self, sensor: &str) -> String {
        format!("Followed: {sensor}")
    }

    fn followed_rpm(&self, high: f32, low: f32) -> String {
        format!("  {high:.0} rpm at the high step, {low:.0} rpm at the low one")
    }

    fn several_followed(&self) -> &'static str {
        SEVERAL_FOLLOWED
    }

    fn nothing_stored(&self) -> &'static str {
        "Nothing is saved."
    }

    fn pair_by_calibrating(&self) -> &'static str {
        "The output is paired once its fan is calibrated by this\nsensor:"
    }

    fn proof_opening(&self, control: &str, tachometer: &str, duty: f32) -> [String; 3] {
        let keeper = if of_a_device(control) {
            "the device"
        } else {
            "the board"
        };
        [
            format!("Proving {control}, measured by {tachometer}."),
            format!(
                "HardwareCockpit first watches {keeper}, then drives the output to {duty:.0} % and hands"
            ),
            "it back. This takes about a minute. Ctrl+C cancels and hands the fan back.".to_owned(),
        ]
    }

    fn proof_part(&self, code: &str, control: &str) -> Option<&'static str> {
        proof_part(code, control)
    }

    fn proof_passed(&self, before: f32, driven: f32, after: f32, control: &str) -> String {
        proof_passed(before, driven, after, control)
    }

    fn proof_passed_why(&self, control: &str) -> &'static str {
        proof_passed_why(control)
    }

    fn proof_problem(&self, code: &str, control: &str) -> String {
        proof_problem(code, control)
    }

    fn proof_passed_line(&self, measured: &str) -> String {
        format!("Proof passed: {measured}")
    }

    fn proof_failed(&self, why: Option<&str>) -> String {
        match why {
            Some(why) => format!("Proof not passed: {why}"),
            None => "Proof not passed.".to_owned(),
        }
    }

    fn proof_record(&self, file: &str) -> String {
        format!("Record: %ProgramData%\\HardwareCockpit\\logs\\{file}")
    }

    fn which_chip(&self) -> &'static str {
        "Which chip? Its ID is shown by  hwcockpit status  (for example lpc/nct6687d)"
    }

    fn consent_question(&self) -> &'static str {
        CONSENT_QUESTION
    }

    fn consented(&self, chip: &str) -> String {
        format!("Agreed for {chip}.")
    }

    fn consent_given_why(&self) -> &'static str {
        CONSENT_GIVEN_WHY
    }

    fn output_consent_question(&self) -> &'static str {
        "This chip has not been checked on any device, and this output cannot be checked \
         beforehand (pump or no speed signal). Take it over?"
    }

    fn output_consent_given_why(&self) -> &'static str {
        OUTPUT_CONSENT_GIVEN_WHY
    }

    fn file_name_missing(&self, command: &str) -> String {
        format!("The file name is missing: {command} <file>")
    }

    fn reload_takes_nothing(&self, extra: &str) -> String {
        format!("Extra argument: {extra}. reload reads the service’s own file.")
    }

    fn backups_none(&self) -> &'static str {
        "There are no saved versions. Copies are only made once a configuration has been saved."
    }

    fn backups_heading(&self) -> &'static str {
        "Saved versions of the configuration, the newest first:"
    }

    fn revision(&self, revision: u64) -> String {
        format!("Revision {revision}")
    }

    fn backup_damaged(&self) -> &'static str {
        "damaged – cannot be restored"
    }

    fn backup_holds(&self, curves: usize, profiles: usize) -> String {
        format!(
            "{curves} {}, {profiles} {}",
            if curves == 1 { "curve" } else { "curves" },
            if profiles == 1 { "profile" } else { "profiles" }
        )
    }

    fn backup_format(&self, format: u32) -> String {
        format!("before the change · format {format}")
    }

    fn not_json_writable(&self) -> &'static str {
        "The configuration could not be written as JSON."
    }

    fn not_written(&self, file: &Path, error: &dyn Display) -> String {
        format!("{} could not be written: {error}", file.display())
    }

    fn not_opened(&self, file: &Path, error: &dyn Display) -> String {
        format!("{} could not be opened: {error}", file.display())
    }

    fn not_read(&self, file: &Path, error: &dyn Display) -> String {
        format!("{} could not be read: {error}", file.display())
    }

    fn not_json(&self, file: &Path, error: &dyn Display) -> String {
        format!("{} is not JSON: {error}", file.display())
    }

    fn too_large(&self, file: &Path, size: u64, most: u64) -> String {
        format!(
            "{} is too large for a configuration at {size} bytes (at most {most}).",
            file.display()
        )
    }

    fn not_a_config(&self, file: &Path, error: &dyn Display) -> String {
        format!("{} is not a configuration: {error}", file.display())
    }

    fn contents(&self, config: &Config) -> String {
        contents(config)
    }

    /// The window's two (`exported`, `exported_to`).
    fn exported(&self, file: &Path) -> String {
        format!("Configuration exported. Saved as {}", file.display())
    }

    fn export_revision(&self, revision: u64, contents: &str) -> String {
        format!("Revision {revision}: {contents}.")
    }

    fn exported_without_accounts(&self) -> &'static str {
        EXPORTED_WITHOUT_ACCOUNTS
    }

    fn importing(&self, file: &Path, contents: &str) -> String {
        format!("Importing {}: {contents}.", file.display())
    }

    fn imported(&self, kept: &[String]) -> String {
        imported(kept)
    }

    fn now_revision(&self, revision: u64) -> String {
        format!("The configuration now has revision {revision}.")
    }

    fn log_level_kept(&self, level: LogLevel, granted: &[Right]) -> String {
        format!(
            "The log level stays {}; this session has {}.",
            log_level(level),
            rights(granted)
        )
    }

    fn not_imported(&self, file: &Path) -> String {
        format!("{} was not imported:", file.display())
    }

    fn reloaded(&self, revision: u64) -> String {
        format!(
            "Configuration file reloaded – it now has revision {revision} and applies from now on."
        )
    }

    fn nothing_to_reload(&self) -> &'static str {
        "The service has no configuration file – there is nothing to reload."
    }

    fn reload_refused(&self) -> &'static str {
        "The configuration file was not taken:"
    }

    fn previous_config_holds(&self) -> &'static str {
        "The previous configuration still applies."
    }

    fn would_be_invalid(&self, file: &Path) -> String {
        format!("{} would not be valid:", file.display())
    }

    fn invalid_here(&self, file: &Path) -> String {
        format!("{} would not be valid on this computer:", file.display())
    }

    fn valid(&self, file: &Path, contents: &str) -> String {
        format!("{} is valid: {contents}.", file.display())
    }

    fn too_new(&self, versions: Option<(u32, u32)>) -> String {
        too_new(versions)
    }

    fn only_warnings(&self, switch: &str) -> String {
        format!(
            "These are warnings, not errors. Whoever has read them and wants the file as it is \
             repeats the command with {switch}."
        )
    }

    fn history_verb_missing(&self) -> &'static str {
        "The subcommand is missing: hwcockpit history export <file> [prefix]"
    }

    fn history_file_missing(&self) -> &'static str {
        "The file name is missing: hwcockpit history export <file> [prefix]"
    }

    fn no_sensors(&self) -> &'static str {
        "The service reports no sensors."
    }

    fn no_sensor_with(&self, prefix: &str) -> String {
        format!("No sensor begins with “{prefix}”. The IDs are shown by: hwcockpit sensors")
    }

    fn history_written(
        &self,
        sensors: usize,
        moments: usize,
        file: &Path,
        span: Option<(&str, &str)>,
    ) -> String {
        let span = span.map_or_else(String::new, |(first, last)| {
            format!(", {first} to {last} UTC")
        });
        let sensors_noun = if sensors == 1 { "sensor" } else { "sensors" };
        let moments_noun = if moments == 1 { "moment" } else { "moments" };
        format!(
            "{sensors} {sensors_noun}, {moments} {moments_noun} written to {}{span}.",
            file.display()
        )
    }

    fn seconds_missing(&self, flag: &str) -> String {
        format!("The number of seconds is missing after {flag}.")
    }

    fn detailed_only(&self, flag: &str) -> String {
        format!("{flag} belongs to the detailed report: hwcockpit report --detailed {flag} …")
    }

    fn not_a_duration(&self, value: &str, most: u32) -> String {
        format!("Not a duration: {value}. Possible: whole seconds from 1 to {most}.")
    }

    fn report_right_missing(&self) -> &'static str {
        "Only a session with the right “Operate” may make the report. The detailed report needs \
         no service: hwcockpit report --detailed"
    }

    fn report_busy(&self) -> &'static str {
        "The service is making another report right now. Only one is made at a time – try again \
         in a moment."
    }

    fn report_empty(&self) -> &'static str {
        "The service delivered an empty report."
    }

    fn report_written(&self, file: &Path) -> String {
        format!("Report written: {}", file.display())
    }

    fn report_read_first(&self) -> &'static str {
        "Please read it through before passing it on. The report does not name the computer, \
         and serial numbers in it are replaced by tokens."
    }

    fn detailed_written(&self, file: &Path) -> String {
        format!("Detailed report written: {}", file.display())
    }

    fn service_program_missing(&self, folder: &Path, installed: &str, built: &str) -> String {
        format!(
            "The service’s program is missing: neither {installed} nor {built} is in {}. It comes \
             with the installation of HardwareCockpit; installing again puts it back.",
            folder.display()
        )
    }

    fn detailed_ended(&self, ended: Ended, waited: &str, out: &Path, left: bool) -> Vec<String> {
        detailed_ended(ended, waited, out, left)
    }

    fn detailed_announced(&self, length: &str) -> String {
        format!(
            "Detailed report: the service’s program measures for {length}, with administrator \
             rights – Windows asks right after this."
        )
    }

    /// The ticks' names, as the window's report card has them
    /// (`detailed_load`, `detailed_firmware`, `detailed_registers`).
    fn tick_load(&self) -> &'static str {
        "Generate load"
    }

    fn tick_load_risk(&self) -> &'static str {
        "The processor and the memory are fully loaded for part of the run. The computer gets \
         warm, the fans get loud."
    }

    fn tick_firmware(&self) -> &'static str {
        "Send firmware commands"
    }

    fn tick_firmware_risk(&self) -> &'static str {
        "The processor is asked through its firmware for the table of its SMU, even where the \
         service does not read it."
    }

    fn tick_registers(&self) -> &'static str {
        "Read extended registers"
    }

    fn tick_registers_risk(&self) -> &'static str {
        "The memory controller’s registers are read, which the service does not read."
    }

    fn no_ticks(&self) -> &'static str {
        "Without load, without firmware commands, without extended registers: what is read is \
         what the service reads as well."
    }

    fn waited_at_most(&self, span: &str) -> String {
        format!("This waits {span} at the most. Ctrl+C ends only the waiting, not the run.")
    }

    fn which_start_type(&self) -> &'static str {
        "Which start type? hwcockpit service start-type automatic|manual|disabled"
    }

    fn what_of_service(&self) -> &'static str {
        "What should happen to the service? hwcockpit service stop|start|restart|start-type"
    }

    fn scm_failed(&self, problem: &dyn Display) -> String {
        format!("Windows’ service control did not play along: {problem}")
    }

    fn service_stopped(&self) -> String {
        format!("The service is stopped. {SERVICE_BIOS}")
    }

    fn service_not_running(&self) -> &'static str {
        "The service is not running."
    }

    fn service_running(&self) -> &'static str {
        "The service is running."
    }

    fn service_already_running(&self) -> &'static str {
        "The service is running already."
    }

    fn service_not_installed(&self, name: &str) -> String {
        format!("The service “{name}” is not installed on this computer.")
    }

    fn service_disabled(&self) -> &'static str {
        "The service is disabled and does not start like that. The start type can be changed in \
         the services console (services.msc)."
    }

    fn service_ended(&self, code: u32) -> String {
        format!(
            "The service ended again at once (code {code}). Its log says why:  hwcockpit log-level  \
             names the folder."
        )
    }

    fn service_held_by_another_run(&self) -> &'static str {
        "The service ended again at once: another run of the service already controls the fans, \
         such as one with  --console  in a console window. End that one first, then start the \
         service. The entry is in the Windows event log under “Application”, source HardwareCockpit, \
         event 32."
    }

    fn service_pending(&self, seconds: u64, stopping: bool, name: &str) -> String {
        let what = if stopping { "stopped" } else { "started" };
        format!(
            "The service has not {what} after {seconds} s. How it stands is shown by:  sc query {name}"
        )
    }

    fn start_type_name(&self, how: StartType) -> &'static str {
        match how {
            StartType::Automatic => START_TYPE_AUTOMATIC,
            StartType::Manual => START_TYPE_MANUAL,
            StartType::Disabled => START_TYPE_DISABLED,
            StartType::Other => "Other",
        }
    }

    /// The window's receipt (`start_type_changed`).
    fn start_type_changed(&self, name: &str) -> String {
        format!("Start type “{name}” applies from now on.")
    }

    fn start_type_means(&self, how: StartType) -> String {
        match how {
            StartType::Automatic => START_AUTOMATIC.to_owned(),
            StartType::Manual => "The service no longer starts with Windows, only when asked:  \
                                  hwcockpit service start"
                .to_owned(),
            StartType::Disabled => {
                format!("{START_DISABLED}:  hwcockpit service start-type manual")
            }
            StartType::Other => String::new(),
        }
    }

    fn start_type_not_set(&self, what: &str) -> String {
        format!("The start type could not be set ({what}).")
    }

    fn what_of_driver(&self) -> &'static str {
        "What should happen to the driver? hwcockpit driver install"
    }

    fn driver_setup_missing(&self, setup: &Path) -> String {
        format!(
            "The driver’s setup is missing: {}. It comes with the installation of HardwareCockpit; \
             installing again puts it back.",
            setup.display()
        )
    }

    fn driver_setup_altered(&self, setup: &Path) -> String {
        format!(
            "The driver’s setup is not the one that came with HardwareCockpit: {}. Its checksum \
             (SHA-256) does not match, so it is not started. Installing HardwareCockpit again puts \
             the right one back.",
            setup.display()
        )
    }

    fn driver_installing(&self) -> &'static str {
        "PawnIO is being installed …"
    }

    fn driver_setup_not_started(&self, problem: &dyn Display) -> String {
        format!("The driver’s setup could not be started: {problem}")
    }

    fn driver_installed(&self) -> &'static str {
        "PawnIO is installed. The service restarts to find it."
    }

    fn driver_needs_reboot(&self) -> &'static str {
        "PawnIO is installed and needs the computer to restart. Until then HardwareCockpit only reads \
         and drives no fans."
    }

    fn driver_failed(&self, code: i32) -> String {
        format!("The driver could not be installed (code {code}).")
    }

    fn driver_no_code(&self) -> &'static str {
        "The driver’s setup ended without naming a code."
    }

    fn switch_line(&self, switch: Switch, on: bool, standard: bool) -> String {
        switch_line(switch, on, standard)
    }

    fn already(&self, switch: Switch, on: bool) -> String {
        let what = match switch {
            Switch::EventLog => "The Windows event log",
            Switch::EmbeddedController => "Reading the embedded controller",
            Switch::SmuTable => "Reading the SMU table",
            Switch::AsusFans => "Reading the fans through the ASUS firmware",
        };
        format!("{what} is {} already.", on_off(on))
    }

    fn silent_about(&self, switch: Switch) -> &'static str {
        match switch {
            Switch::EventLog => "",
            Switch::EmbeddedController => "The service says nothing about the embedded controller.",
            Switch::SmuTable => "The service says nothing about an SMU table of this processor.",
            Switch::AsusFans => "The service says nothing about a notebook’s fans.",
        }
    }

    fn event_log_changed(&self, on: bool) -> &'static str {
        if on {
            "The Windows event log now receives the important events."
        } else {
            "HardwareCockpit no longer writes anything to the Windows event log."
        }
    }

    fn event_log_where(&self) -> &'static str {
        "The entries are in the Event Viewer under “Windows Logs > Application”, source HardwareCockpit."
    }

    fn event_log_what(&self) -> &'static str {
        EVENT_LOG_WHAT
    }

    fn event_log_rest(&self) -> &'static str {
        EVENT_LOG_REST
    }

    fn event_log_always(&self) -> &'static str {
        EVENT_LOG_ALWAYS
    }

    fn ec_changed(&self, on: bool) -> &'static str {
        if on {
            "The embedded controller is now read."
        } else {
            "HardwareCockpit no longer addresses the embedded controller."
        }
    }

    fn ec_risk(&self) -> &'static str {
        EC_RISK
    }

    fn ec_state(&self, state: &str, reason: Option<&str>) -> String {
        ec_state(state, reason)
    }

    fn af_changed(&self, on: bool) -> &'static str {
        if on {
            "The fans are now read through the firmware."
        } else {
            "HardwareCockpit no longer asks the firmware for the fans."
        }
    }

    fn af_risk(&self) -> &'static str {
        AF_RISK
    }

    fn af_state(&self, state: &str, reason: Option<&str>, listed: bool) -> String {
        af_state(state, reason, listed)
    }

    fn af_listed(&self, model: &str) -> String {
        format!("This model ({model}) is listed: its fans are read without the switch.")
    }

    fn af_read(&self, sensors: &str) -> String {
        format!("Read: {sensors}")
    }

    fn smu_changed(&self, on: bool) -> &'static str {
        if on {
            "The SMU table is now read."
        } else {
            "HardwareCockpit no longer sends the SMU anything."
        }
    }

    fn smu_risk(&self) -> &'static str {
        SMU_RISK
    }

    fn smu_state(&self, state: &str, reason: Option<&str>) -> String {
        smu_state(state, reason)
    }

    fn smu_version(&self, version: u32) -> String {
        format!("Table version: 0x{version:08X}")
    }

    fn smu_memory_clock(&self, found: f32, expected: f32) -> String {
        format!("Memory clock in the table: {found:.0} MHz, expected: {expected:.0} MHz")
    }

    fn log_level_line(&self, level: LogLevel, standard: bool) -> String {
        let standard = if standard { " (default)" } else { "" };
        format!("Log level        : {}{standard}", log_level(level))
    }

    /// The window's sentence (`log_files_in`): the label says where, the
    /// brackets how long.
    fn log_files_line(&self, directory: Option<&str>) -> String {
        match directory {
            Some(directory) => format!("Log files        : {directory} (deleted after 7 days)"),
            None => format!("Log files        : {LOG_NO_FILE}"),
        }
    }

    fn log_level_overridden(&self) -> &'static str {
        LOG_LEVEL_OVERRIDDEN
    }

    fn log_level_changed(&self, level: LogLevel) -> String {
        format!("Log level “{}” applies from now on.", log_level(level))
    }

    fn log_level_already(&self, level: LogLevel) -> String {
        format!("The log level is {} already.", log_level(level))
    }

    fn which_floor_change(&self) -> String {
        "Which change? Possible are pump off, no-pump, may-stand, minimum <percent> and \
         stop <percent|none>."
            .to_owned()
    }

    fn not_a_percent(&self, value: &str) -> String {
        format!("“{value}” is no percentage from 0 to 100. Decimals with a point: 12.5")
    }

    fn unknown_output(&self, control: &str) -> String {
        format!("The service knows no output “{control}”. The IDs are shown by  hwcockpit sensors")
    }

    fn floor_changed(&self, control: &str, change: FloorChange) -> String {
        match change {
            FloorChange::PumpOff => format!("{control}: the role “Pump” is taken off."),
            FloorChange::NoPump => format!("{control}: saved that no pump hangs here."),
            FloorChange::MayStand => format!("{control}: may stand still now (0 %)."),
            FloorChange::Minimum(percent) => format!("{control}: minimum now {percent} %."),
            FloorChange::Stop(Some(percent)) => format!("{control}: stop now at {percent} %."),
            FloorChange::Stop(None) => format!("{control}: no stop any more."),
        }
    }

    fn floor_already(&self, control: &str, change: FloorChange) -> String {
        let said = match change {
            FloorChange::PumpOff => format!("{control} does not have the role “Pump”."),
            FloorChange::NoPump => format!("It is saved already that no pump hangs on {control}."),
            FloorChange::MayStand => format!("{control} may stand still already."),
            FloorChange::Minimum(percent) => {
                format!("The minimum of {control} is {percent} % already.")
            }
            FloorChange::Stop(Some(percent)) => {
                format!("The stop of {control} is at {percent} % already.")
            }
            FloorChange::Stop(None) => format!("{control} has no stop."),
        };
        format!("{said} Nothing was changed.")
    }

    fn floor_conflict(&self) -> &'static str {
        "The configuration was changed somewhere else between reading and saving. Nothing was \
         saved. Please repeat the command."
    }

    fn floor_invalid(&self, why: &str) -> String {
        format!("The service refused the value: {why} Nothing was saved.")
    }

    fn which_program(&self) -> &'static str {
        "Which program? Its ID is shown by  hwcockpit external"
    }

    fn already_allowed(&self, program: &str) -> String {
        format!("{program} is allowed already and asks for nothing new.")
    }

    fn allowed_now(&self, program: &str) -> String {
        format!("{program} is allowed and may deliver its sensors.")
    }

    fn not_waiting(&self, program: &str) -> String {
        format!("{program} is waiting for no decision.")
    }

    fn denied_new(&self, program: &str) -> String {
        format!("Refused what {program} newly asks for; what it was allowed before stays.")
    }

    fn denied(&self, program: &str) -> String {
        format!("{program} is denied.")
    }

    fn neither(&self, program: &str) -> String {
        format!("{program} is neither allowed nor waiting.")
    }

    fn revoked(&self, program: &str) -> String {
        format!("{program} is no longer allowed; its sensors disappear.")
    }

    fn no_programs(&self) -> &'static str {
        "No program is allowed, and none is waiting."
    }

    fn program_waiting(&self, name: &str, id: &str, account: &str, validity: u32) -> String {
        format!("Waiting: {name} ({id}), account {account}, values valid for {validity} s")
    }

    fn allow_or_deny(&self, id: &str) -> String {
        format!("  Allow: hwcockpit external allow {id}   Deny: hwcockpit external deny {id}")
    }

    fn program_allowed(&self, name: &str, id: &str, account: &str, validity: u32) -> String {
        format!("Allowed: {name} ({id}), account {account}, values valid for {validity} s")
    }

    fn external_kind(&self, kind: ExternalKind) -> &'static str {
        match kind {
            ExternalKind::Temperature => "temperature",
            ExternalKind::Speed => "speed",
            ExternalKind::Flow => "flow",
        }
    }

    fn full_speed_asked(&self) -> &'static str {
        "All fans go to 100 % at the next cycle – without a saved state, until the computer \
         restarts. hwcockpit status says so once it has happened."
    }

    fn full_speed_not_unreadable(&self) -> &'static str {
        "The saved hardware state is readable in this run – HardwareCockpit controls the fans itself, \
         and 100 % on request exists only without it."
    }

    fn what_of_window(&self) -> &'static str {
        "What should happen to the window? hwcockpit window show|hide"
    }

    fn window_opening(&self) -> &'static str {
        "The window is opening."
    }

    fn window_hidden(&self) -> &'static str {
        "The window is closed; HardwareCockpit stays in the notification area."
    }

    fn interface_not_running(&self) -> &'static str {
        "The interface is not running."
    }

    fn interface_unreachable(&self, problem: &dyn Display) -> String {
        format!("The interface could not be reached: {problem}")
    }

    fn interface_not_elevated(&self) -> &'static str {
        "From a console with administrator rights the command line does not start it – it would \
         run elevated itself. Repeat without administrator rights, or open HardwareCockpit from the \
         Start menu."
    }

    fn interface_missing(&self) -> &'static str {
        "The interface is not running, and its program cannot be found."
    }

    fn interface_starting(&self) -> &'static str {
        "The interface is being started."
    }

    fn not_started(&self, program: &Path, error: &dyn Display) -> String {
        format!("{} could not be started: {error}", program.display())
    }
}

#[cfg(test)]
mod tests;
