// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The English catalogue held to the window's English words (ADR-0240), as
//! the German one is held to the window's German words (`WINDOW_SAID` in
//! `de.rs`).

use hwcockpit_config::LogLevel;
use hwcockpit_ipc::SystemStatus;
use serde_json::json;

use super::*;
use crate::words::tests::{a_refusal, a_rule, a_status, an_alarm};

/// An output of a mainboard chip, and one of a USB device.
const CHIP: &str = "lpc/nct6799d/control/1";
const DEVICE: &str = "hid/16d0-0b4b/control/0";

/// What this program says where the window's English catalogue said the
/// same, under what says it - a constant here by its name, a sentence by
/// the call that words it, a text of the window's own by its method there
/// and the case -, as it read on 2026-11-14 (the two warnings of ADR-0269 as
/// they read on 2026-11-18, the proof run's two texts of a hand-back to a
/// device and the texts of 2026-11-20 as they read that day): whole, or -
/// where this program
/// leads in or goes on with words of its own - the part the window said.
/// Composed by the window's own sentence where the window builds it from
/// pieces.
const WINDOW_SAID: [(&str, &str); 227] = [
    (
        "AF_RISK",
        "HardwareCockpit asks for the speed through a firmware method whose code nobody has checked on this model. On the one model checked, the same method sets a value for other IDs or hands the call to the firmware’s system management mode. HardwareCockpit asks only fixed fan IDs and sets nothing itself. What this firmware does with them has not been checked.",
    ),
    (
        "AF_UNTIL",
        "until the switch is turned off and on again or the service restarts",
    ),
    ("AF_UNTIL_LISTED", "until the service restarts"),
    (
        "ALL_FULL",
        "All fans run at 100 % – without a saved state, until the computer restarts.",
    ),
    (
        "CALIBRATE_FIRST_WHY",
        "Until a calibration has shown that the fan follows the output, the board keeps it.",
    ),
    ("CALIBRATE_TITLE", "Calibrate fan"),
    (
        "CALIBRATION_LOUD",
        "The fan spins up audibly and stops in between. This takes a few minutes.",
    ),
    (
        "CALIBRATION_WHAT",
        "HardwareCockpit runs this output down once from 100 % to a standstill and back up.",
    ),
    (
        "CARD_REFUSED",
        "HardwareCockpit neither calibrates nor identifies a graphics card's fan: the card controls it itself, keeps it above its own minimum and cannot stop it.",
    ),
    (
        "CHANGED_ELSEWHERE",
        "The configuration was just changed several times in a row somewhere else. Nothing was saved",
    ),
    ("COLUMN_DUTY", "Duty"),
    ("COLUMN_ID", "ID"),
    ("COLUMN_NAME", "Name"),
    ("COLUMN_VALUE", "Current"),
    (
        "CONNECTION_DROPPED",
        "The connection to the service broke off.",
    ),
    (
        "CONSENT_GIVEN_WHY",
        "Its outputs are calibrated first and regulated after that; “Prove writing” lifts the mark “Chip unchecked” on this computer.",
    ),
    (
        "CONSENT_QUESTION",
        "This chip is written through its embedded controller and has not been checked on any device. Take it over?",
    ),
    (
        "CONSENT_REFUSED",
        "This output's chip is written through its embedded controller, and nobody has agreed to its takeover yet",
    ),
    (
        "CONSENT_WAITING",
        "This chip is written through its embedded controller and has not been checked on any device. Until somebody agrees to the takeover, the board keeps it.",
    ),
    (
        "EC_RISK",
        "The embedded controller belongs to the firmware. HardwareCockpit reads it without the firmware’s lock, which cannot be reached on Windows. If the firmware accesses it at the same moment, it or HardwareCockpit can read or write a wrong value. HardwareCockpit itself only reads. This has not been checked on this board.",
    ),
    (
        "EVENT_LOG_ALWAYS",
        "Even when it is off, what an administrator must be able to find goes there – such as the report of a crash, hardware access blocked, a second run of the service.",
    ),
    (
        "EVENT_LOG_REST",
        "Everything else stays in the log file only.",
    ),
    (
        "EVENT_LOG_WHAT",
        "such as a service that does not start, an emergency rule that takes hold and ends again, a hand-back that failed, an unreadable configuration or a crash in the service.",
    ),
    (
        "HANDED_BACK",
        "The fan is back on its previous control. Nothing was saved.",
    ),
    (
        "LOG_LEVEL_OVERRIDDEN",
        "The environment variable HWCOCKPIT_LOG is set for the service. It decides instead of this setting until it is removed.",
    ),
    (
        "LOG_NO_FILE",
        "The service is not writing a log file at the moment: it could not secure its data folder – for instance because it was started without administrator rights.",
    ),
    ("NONE_FOLLOWED", "No speed sensor followed."),
    (
        "NONE_FOLLOWED_ASK",
        "Is a fan with a speed signal on this header?",
    ),
    ("OUTPUT", "Output"),
    ("PROTOCOL_VERSION", "Protocol version"),
    (
        "PROVE_FIRST_WHY",
        "This device is written as a template describes it and has not been checked on any device. Until “Prove writing” has passed here, it regulates this output itself.",
    ),
    ("RESULT_START", "Starts from standstill at"),
    ("RESULT_STOP", "Stops at"),
    (
        "RULE_HOLDS_NOTHING",
        "ready – processor at the emergency threshold, nothing to move on this computer",
    ),
    ("RULE_UNARMED", "not ready – it has no source"),
    (
        "SERVICE_BIOS",
        "The BIOS controls all fans – HardwareCockpit neither controls nor watches.",
    ),
    (
        "SEVERAL_FOLLOWED",
        "Several speed sensors followed – probably a Y-cable:",
    ),
    (
        "SMU_RISK",
        "To read the table, HardwareCockpit sends the processor’s management unit a command with every reading – through a mailbox that tuning programs use as well. HardwareCockpit takes the shared lock for it and sends only the fixed commands that ask for the table. A program that does not take the lock can come in between: then its command runs with HardwareCockpit’s arguments, or HardwareCockpit’s with its own. Which value sits where in the table has not been published by AMD; this has not been checked on this processor.",
    ),
    (
        "SMU_UNTIL",
        "until the switch is turned off and on again or the service restarts",
    ),
    (
        "STALE_LEGEND",
        "Stale value: the source no longer delivers valid readings. The last one is shown; a curve on this sensor is in its failure behaviour.",
    ),
    ("START_AUTOMATIC", "service starts with Windows."),
    (
        "START_DISABLED",
        "cannot be started until the start type is changed again",
    ),
    ("START_TYPE_AUTOMATIC", "Automatic"),
    ("START_TYPE_DISABLED", "Disabled"),
    ("START_TYPE_MANUAL", "Manual"),
    (
        "STILL_WHY",
        "has not moved for 10 min although the load swung",
    ),
    // The refusal of a calibration or an identification of an output that
    // waits for a consent of its own (ADR-0252), as it read on 2026-11-20:
    // the part before the window's button.
    (
        "UNCHECKABLE_REFUSED",
        "This chip has not been checked on any device, and this output cannot be checked beforehand (pump or no speed signal) – until somebody agrees to its takeover, it is neither calibrated nor identified.",
    ),
    (
        "UNPROVEN_REFUSED",
        "This device has not been proven on this computer yet. Until “Prove writing” has passed, HardwareCockpit writes to it for that proof alone.",
    ),
    (
        "UNREACHABLE",
        "The service is not running or cannot be reached.",
    ),
    (
        "WHICH_TACHOMETER",
        "Which speed sensor belongs to this fan? Without one, the service does not measure.",
    ),
    (
        "af_changed(false)",
        "HardwareCockpit no longer asks the firmware for the fans.",
    ),
    (
        "af_changed(true)",
        "The fans are now read through the firmware.",
    ),
    (
        "af_state(no_interface, Some(\"access_denied\"))",
        "The firmware’s interface could not be opened: Windows denied access.",
    ),
    (
        "af_state(no_interface, Some(\"failed\"))",
        "The firmware’s interface could not be opened – HardwareCockpit asks nothing.",
    ),
    (
        "af_state(no_interface, Some(\"no_class\"))",
        "This firmware offers no interface for the fans – HardwareCockpit asks nothing.",
    ),
    (
        "af_state(no_interface, Some(\"no_instance\"))",
        "The firmware’s interface belongs to another device here – HardwareCockpit asks nothing.",
    ),
    (
        "af_state(off, None)",
        "Off – HardwareCockpit does not ask the firmware for the fans.",
    ),
    ("af_state(reading, None)", "On – the fans are read."),
    (
        "af_state(stopped, failed, false)",
        "Stopped: the firmware refused the query several times. HardwareCockpit no longer asks it until the switch is turned off and on again or the service restarts.",
    ),
    (
        "af_state(stopped, failed, true)",
        "Stopped: the firmware refused the query several times. HardwareCockpit no longer asks it until the service restarts.",
    ),
    (
        "af_state(stopped, no_answer, false)",
        "Stopped: the firmware did not answer in time several times. HardwareCockpit no longer asks it until the switch is turned off and on again or the service restarts.",
    ),
    (
        "af_state(stopped, no_answer, true)",
        "Stopped: the firmware did not answer in time several times. HardwareCockpit no longer asks it until the service restarts.",
    ),
    (
        "af_state(unlisted, None)",
        "Not an ASUS machine – HardwareCockpit never asks the firmware for the fans.",
    ),
    ("alarm_acknowledged", "acknowledged"),
    ("alarm_rank(high)", "HIGH"),
    ("alarm_rank(medium)", "MEDIUM"),
    ("alarm_title(bus_held, None)", "Hardware access blocked"),
    ("alarm_title(bus_held, x)", "Access to “x” blocked"),
    (
        "alarm_title(control_undriveable, None)",
        "Output not controllable",
    ),
    (
        "alarm_title(control_undriveable, x)",
        "Output “x” not controllable",
    ),
    (
        "alarm_title(emergency, None)",
        "Emergency – all controlled fans at 100 % or back with their device",
    ),
    (
        "alarm_title(emergency_source_lost, None)",
        "Emergency rule without a reading",
    ),
    ("alarm_title(fan_stopped, None)", "Fan at a standstill"),
    ("alarm_title(fan_stopped, x)", "Fan “x” at a standstill"),
    (
        "alarm_title(foreign_writer, None)",
        "Another program is controlling an output",
    ),
    (
        "alarm_title(foreign_writer, x)",
        "Another program is controlling “x”",
    ),
    ("alarm_title(pump_stopped, None)", "Pump at a standstill"),
    ("alarm_title(pump_stopped, x)", "Pump “x” at a standstill"),
    (
        "alarm_title(sensor_failed, None)",
        "Curve without a reading",
    ),
    (
        "alarm_title(sensor_failed, x)",
        "Curve of “x” without a reading",
    ),
    (
        "alarm_title(state_unreadable, None)",
        "Saved hardware state unreadable",
    ),
    (
        "all_full_refusal(unsupported, not_unreadable)",
        "The saved hardware state is readable in this run – HardwareCockpit controls the fans itself, and 100 % on request exists only without it.",
    ),
    (
        "another_running",
        "A calibration or detection is already running. Only one fan is driven at a time.",
    ),
    (
        "bus_busy_why(lpc/nct6798d)",
        "Another program is holding access to lpc/nct6798d. HardwareCockpit waits instead of cutting in: the readings there are missing, and HardwareCockpit drives the fans connected there again only once access is free. Close the program that is holding it.",
    ),
    ("calibration_problem(cancelled)", "Cancelled."),
    (
        "calibration_problem(disconnected)",
        "The connection to the service broke off.",
    ),
    (
        "calibration_problem(does_not_follow)",
        "The speed did not follow the output – hardly faster at 100 % than at the bottom. The output does not seem to drive this fan, and HardwareCockpit does not regulate it.",
    ),
    (
        "calibration_problem(emergency)",
        "The emergency rule tripped – a machine at its limit is not calibrated.",
    ),
    (
        "calibration_problem(lost)",
        "The service lost track of the measurement and ended it.",
    ),
    (
        "calibration_problem(machine_woke)",
        "The computer was asleep in between.",
    ),
    (
        "calibration_problem(never_turned)",
        "The fan did not turn even at 100 %. Is the right speed sensor chosen?",
    ),
    (
        "calibration_problem(no_speed_reading)",
        "The speed sensor delivers no reading – without it nothing can be measured.",
    ),
    (
        "calibration_problem(not_stored)",
        "Measured, but the result could not be saved.",
    ),
    (
        "calibration_problem(out_of_budget)",
        "The measurement took too long.",
    ),
    (
        "calibration_problem(rescanned)",
        "The hardware was detected again in between.",
    ),
    (
        "calibration_problem(source_lost)",
        "The emergency rule has had no reading for 30 seconds – without it as a safeguard nothing is measured.",
    ),
    // The job ended for a standing pump or processor fan (ADR-0255), as it
    // read on 2026-11-20.
    (
        "calibration_problem(stall_full)",
        "An output with the role pump or CPU stands still although it is being driven – while every fan runs at full speed for it, nothing is measured.",
    ),
    ("calibration_problem(stopping)", "The service was stopped."),
    (
        "calibration_problem(write_failed)",
        "The output could not be written.",
    ),
    (
        "calibration_refusal(busy, x)",
        "A calibration or detection is running on x right now. Only one fan is driven at a time.",
    ),
    (
        "calibration_refusal(invalid_params)",
        "The details given do not fit.",
    ),
    (
        "calibration_refusal(unsupported, data_directory_unsafe)",
        "Without a secured data folder HardwareCockpit drives no fan – the state before the takeover could not be saved safely.",
    ),
    (
        "calibration_refusal(unsupported, emergency_unarmed)",
        "Without an emergency rule HardwareCockpit drives no fan – the processor's temperature cannot be read.",
    ),
    (
        "calibration_refusal(unsupported, no_speed_sensor)",
        "This machine reports no speed sensor – there is nothing that could follow.",
    ),
    (
        "calibration_refusal(unsupported, not_writable)",
        "This build may only read this output, not drive it.",
    ),
    (
        "calibration_refusal(unsupported, pump)",
        "A pump is not calibrated: the measurement runs down to a standstill, and a pump must not stand still.",
    ),
    (
        "calibration_refusal(unsupported, pump_not_ruled_out)",
        "HardwareCockpit does not know what is connected to this header. The measurement runs the output down to a standstill – that would harm a pump.",
    ),
    (
        "calibration_refusal(unsupported, state_unreadable)",
        "The saved hardware state is unreadable – HardwareCockpit drives no fan in this run.",
    ),
    (
        "calibration_refusal(unsupported, unguarded)",
        "Without the watchdog and the standby message HardwareCockpit drives no fan – one of the two did not start at start-up.",
    ),
    ("config_sealed", "Configuration unreadable"),
    (
        "config_sealed_why",
        "The service cannot read config.json and leaves the file as it is – nothing is overwritten and nothing is controlled.",
    ),
    ("config_too_new", "Configuration of a newer version"),
    (
        "config_too_new_why(2, 1)",
        "This configuration comes from a newer HardwareCockpit version (format 2); this version knows format 1. Nothing is damaged: the file stays as it is, and nothing is controlled.",
    ),
    (
        "config_too_new_why(kept)",
        "What was changed since is not in it.",
    ),
    (
        "config_too_new_why(none kept)",
        "There is no version from before the change – install the newer version again.",
    ),
    ("detailed_firmware", "Send firmware commands"),
    ("detailed_load", "Generate load"),
    ("detailed_registers", "Read extended registers"),
    (
        "ec_changed(false)",
        "HardwareCockpit no longer addresses the embedded controller.",
    ),
    ("ec_changed(true)", "The embedded controller is now read."),
    (
        "ec_state(no_driver, None)",
        "On, but not readable: the PawnIO driver or its module for the embedded controller is not available.",
    ),
    (
        "ec_state(off, None)",
        "Off – HardwareCockpit does not address the embedded controller.",
    ),
    ("ec_state(reading, None)", "On – the sensors are read."),
    (
        "ec_state(stopped, Some(\"bank_not_restored\"))",
        "Stopped: HardwareCockpit could not set the embedded controller’s register bank back and no longer addresses it until the switch is turned off and on again or the service restarts.",
    ),
    (
        "ec_state(stopped, Some(\"no_answer\"))",
        "Stopped: the embedded controller did not answer several times. HardwareCockpit no longer addresses it until the switch is turned off and on again or the service restarts.",
    ),
    (
        "ec_state(unlisted, None)",
        "No layout of the embedded controller is known for this board – HardwareCockpit never addresses it.",
    ),
    (
        "event_log_changed(false)",
        "HardwareCockpit no longer writes anything to the Windows event log.",
    ),
    (
        "event_log_changed(true)",
        "The Windows event log now receives the important events.",
    ),
    (
        "exported(C:/x.json)",
        "Configuration exported. Saved as C:/x.json",
    ),
    ("holding(None)", "halted"),
    (
        "holding(data_directory_unsafe)",
        "readings only – the data folder is not secured",
    ),
    (
        "holding(emergency_source_lost)",
        "handed back to the BIOS – the emergency rule has no reading",
    ),
    (
        "holding(emergency_unarmed)",
        "readings only – the emergency rule has no source",
    ),
    (
        "holding(no_control)",
        "readings only – this machine reports no output",
    ),
    (
        "holding(no_writable_control)",
        "readings only – no output enabled",
    ),
    (
        "holding(nothing_assigned)",
        "readings only – no output has a curve assigned",
    ),
    ("holding(released)", "handed to the BIOS"),
    ("holding(starting)", "starting"),
    (
        "holding(state_unreadable)",
        "readings only – the saved hardware state is unreadable",
    ),
    (
        "holding(unguarded)",
        "readings only – a safeguard of the service is missing",
    ),
    (
        "imported_kept()",
        "Configuration imported. Exactly what is in the file now applies.",
    ),
    (
        "imported_kept(general.log_level)",
        "Configuration imported. Except for the log level: it stayed as it was – changing it needs the “Manage” right.",
    ),
    (
        "imported_kept(safety, security)",
        "Configuration imported. Stayed as they were, because the “Manage” right is missing: the emergency rule's thresholds, the accounts approved to operate.",
    ),
    (
        "log_level_changed(Warn)",
        "Log level “Warning” applies from now on.",
    ),
    ("log_level_name(Debug)", "Verbose"),
    ("log_level_name(Error)", "Error"),
    ("log_level_name(Info)", "Info"),
    ("log_level_name(Warn)", "Warning"),
    (
        "newer_file(2, 1)",
        "The file comes from a newer version of HardwareCockpit (format 2, this version knows up to 1). Update HardwareCockpit to import it.",
    ),
    (
        "overview_alarms_open(1)",
        "1 alarm open – acknowledged, but still active",
    ),
    (
        "overview_alarms_waiting(2)",
        "2 alarms – not yet acknowledged",
    ),
    (
        "proof_part(before, chip)",
        "The board controls the output – HardwareCockpit watches.",
    ),
    (
        "proof_part(before, device)",
        "The device controls the output – HardwareCockpit watches.",
    ),
    (
        "proof_part(driven, chip)",
        "Taken over and driven – the speed has to follow clearly.",
    ),
    (
        "proof_part(handing_back, chip)",
        "Handed back – every saved byte is being checked.",
    ),
    (
        "proof_part(handing_back, device)",
        "Handed back – the device gets back what it held before (a channel of the Arctic fan controller that stood below 50 %: 50 %).",
    ),
    (
        "proof_part(returning, chip)",
        "The board controls it again – the speed has to return.",
    ),
    (
        "proof_part(returning, device)",
        "The device controls it again – the speed has to return.",
    ),
    (
        "proof_passed_why(chip)",
        "On this computer, writing to this chip is proven now: no mark “Chip unchecked”, and its outputs are controlled without a calibration.",
    ),
    (
        "proof_passed_why(device)",
        "On this computer, writing to this device is proven now: no mark “Device unchecked”, and HardwareCockpit controls its outputs as the profile asks.",
    ),
    (
        "proof_problem(did_not_move, chip)",
        "The speed did not clearly follow the output, or went the wrong way. The chip stays unchecked.",
    ),
    (
        "proof_problem(did_not_move, device)",
        "The speed did not clearly follow the output, or went the wrong way. The device stays unchecked.",
    ),
    (
        "proof_problem(did_not_return, chip)",
        "After the hand-back the speed did not return – the board apparently did not take the output back. The chip stays unchecked.",
    ),
    (
        "proof_problem(did_not_return, device)",
        "After the hand-back the speed did not return – the device apparently did not take the output back. The device stays unchecked.",
    ),
    (
        "proof_problem(not_as_found, chip)",
        "After the hand-back, not every saved byte was back in its register. The chip stays unchecked – the record helps the project.",
    ),
    (
        "proof_problem(not_as_found, device)",
        "After the hand-back, the device did not hold again what it held before (a channel of the Arctic fan controller that stood below 50 %: 50 %). The device stays unchecked – the record helps the project.",
    ),
    (
        "proof_problem(not_stored, chip)",
        "Passed, but the proof could not be stored – the mark stays.",
    ),
    (
        "proof_refused(driven, chip)",
        "A profile is controlling this output right now. The proof run watches the board take it back – set it to BIOS in the profile first.",
    ),
    (
        "proof_refused(driven, device)",
        "A profile is controlling this output right now. The proof run watches the device take it back – set it to “device” in the profile first.",
    ),
    (
        "proof_refused(foreign, chip)",
        "Another program is writing to this output right now – nothing can be proven like that.",
    ),
    (
        "proof_refused(no_chip, chip)",
        "This output belongs to no mainboard chip – what is proven is a chip.",
    ),
    (
        "proof_refused(not_ready, chip)",
        "The service does not have its readings together yet – try again in a moment.",
    ),
    (
        "proof_refused(pump_runs_high, chip)",
        "A pump is only ever driven upwards, and this one is already running high. Prove the chip on another output.",
    ),
    (
        "proof_refused(pump_runs_high, device)",
        "A pump is only ever driven upwards, and this one is already running high. Prove the device on another output.",
    ),
    ("reason(all_full, 100, lpc)", "100 % on request"),
    ("reason(blind, 45, lpc)", "Sensor failed – fixed value 45 %"),
    (
        "reason(blind, None, hid)",
        "Sensor failed – controlled by the device",
    ),
    (
        "reason(blind, None, lpc)",
        "Sensor failed – controlled by the BIOS",
    ),
    ("reason(calibration, 30, lpc)", "Calibration"),
    ("reason(curve, None, lpc)", "Curve"),
    ("reason(emergency, 100, lpc)", "Emergency"),
    (
        "reason(foreign, None, hid)",
        "written by another program – handed back to the device",
    ),
    (
        "reason(foreign, None, lpc)",
        "written by another program – handed back to the BIOS",
    ),
    (
        "reason(foreign_unreturned, None, hid)",
        "written by another program – not handed back to the device",
    ),
    (
        "reason(foreign_unreturned, None, lpc)",
        "written by another program – not handed back to the BIOS",
    ),
    ("reason(hardware, None, hid)", "Controlled by the device"),
    ("reason(hardware, None, lpc)", "Controlled by the BIOS"),
    (
        "reason(implausible, 45, hid)",
        "Sensor implausible – fixed value 45 %",
    ),
    (
        "reason(implausible, None, lpc)",
        "Sensor implausible – controlled by the BIOS",
    ),
    ("reason(manual, None, lpc)", "Fixed value"),
    (
        "reason(source_lost, 100, lpc)",
        "Emergency rule without a reading – full speed",
    ),
    (
        "reason(source_lost, None, hid)",
        "Emergency rule without a reading – controlled by the device",
    ),
    (
        "reason(stall_full, 100, lpc)",
        "Pump or CPU fan at a standstill – full speed",
    ),
    (
        "reason(stall_full, None, hid)",
        "Pump or CPU fan at a standstill – controlled by the device",
    ),
    (
        "reason(undriveable, 100, lpc)",
        "not controllable – full speed",
    ),
    ("reason(undriveable, None, lpc)", "not controllable"),
    // Reached by neither the hand-back nor full speed, as it read on
    // 2026-11-20.
    (
        "reason(undriveable_unreached, None, hid)",
        "not controllable – not reached",
    ),
    ("regulating", "controlling"),
    ("right(Manage)", "Manage"),
    ("right(Operate)", "Operate"),
    ("right(Read)", "Read"),
    (
        "rule_handover(92, 0, 82)",
        "Takes over at 92 °C immediately, hands back below 82 °C",
    ),
    (
        "rule_handover(92, 3, 82)",
        "Takes over at 92 °C after 3 s, hands back below 82 °C",
    ),
    (
        "smu_changed(false)",
        "HardwareCockpit no longer sends the SMU anything.",
    ),
    ("smu_changed(true)", "The SMU table is now read."),
    (
        "smu_state(implausible, Some(\"memory_clock\"))",
        "On, but discarded: the memory clock in the table is not half the speed the firmware names for the memory modules. The table is laid out differently from what HardwareCockpit assumes – none of it is shown.",
    ),
    (
        "smu_state(implausible, Some(\"memory_speed_unknown\"))",
        "On, but discarded: the firmware names no single speed for the memory modules. Without it there is no checking whether the table is laid out as HardwareCockpit assumes – none of it is shown.",
    ),
    (
        "smu_state(no_driver, None)",
        "On, but not readable: the PawnIO driver or its module for the SMU is not available.",
    ),
    (
        "smu_state(off, None)",
        "Off – HardwareCockpit sends the SMU nothing.",
    ),
    ("smu_state(reading, None)", "On – the table is read."),
    (
        "smu_state(stopped, Some(\"code_name\"))",
        "Stopped: the SMU’s module takes the processor for another one. HardwareCockpit sends the SMU nothing until the switch is turned off and on again or the service restarts.",
    ),
    (
        "smu_state(stopped, Some(\"no_table\"))",
        "Stopped: the table could not be read several times. HardwareCockpit sends the SMU nothing more until the switch is turned off and on again or the service restarts.",
    ),
    (
        "smu_state(stopped, Some(\"version_moved\"))",
        "Stopped: the table changed its version while running. HardwareCockpit sends the SMU nothing more until the switch is turned off and on again or the service restarts.",
    ),
    (
        "smu_state(unknown_version, None)",
        "On, but not read: HardwareCockpit does not know the layout of this version of the table. HardwareCockpit sends the SMU nothing more until the switch is turned off and on again or the service restarts.",
    ),
    (
        "smu_state(unlisted, None)",
        "No layout of the SMU table is known for this processor – HardwareCockpit never asks the SMU.",
    ),
    (
        "start_type_changed(automatic)",
        "Start type “Automatic” applies from now on.",
    ),
    (
        "too_new(None)",
        "The file comes from a newer version of HardwareCockpit. Update HardwareCockpit to import it.",
    ),
    (
        "warning(data_directory_unsafe)",
        "The service's data folder could not be secured – HardwareCockpit does not take over any fan.",
    ),
    (
        "warning(driver_certificate_new)",
        "PawnIO is signed with a certificate this version of HardwareCockpit does not know yet – motherboard sensors are missing.",
    ),
    (
        "warning(driver_library_outdated)",
        "The kernel driver's library is too old – motherboard sensors are missing.",
    ),
    (
        "warning(driver_outdated)",
        "The kernel driver is too old – motherboard sensors are missing.",
    ),
    (
        "warning(driver_too_new)",
        "The kernel driver is too new – motherboard sensors are missing.",
    ),
    (
        "warning(driver_unavailable)",
        "The kernel driver is not available – motherboard sensors are missing.",
    ),
    (
        "warning(driver_untrusted)",
        "The kernel driver's library carries no valid signature – motherboard sensors are missing.",
    ),
    (
        "warning(emergency_unarmed)",
        "The emergency rule has no source – HardwareCockpit does not take over any fan.",
    ),
    (
        "warning(no_mainboard_chip)",
        "No supported motherboard chip was detected.",
    ),
    (
        "warning(unguarded)",
        "A safeguard of the service has not started – HardwareCockpit does not take over any fan.",
    ),
];

/// Fails unless `text` is what the window's English catalogue said, as
/// [`WINDOW_SAID`] holds it under `key`.
#[track_caller]
fn held(key: &str, text: &str) {
    assert_eq!(text, said(key), "{key} no longer says what the window said");
}

/// Fails unless `text` holds what the window's English catalogue said under
/// `key` - for a text this program leads in or goes on, or begins with a
/// capital where the window's part does not.
#[track_caller]
fn held_in(key: &str, text: &str) {
    let part = said(key);
    assert!(
        text.to_lowercase().contains(&part.to_lowercase()),
        "{key} no longer holds what the window said: {text}"
    );
}

#[track_caller]
fn said(key: &str) -> &'static str {
    let Some((_, said)) = WINDOW_SAID.iter().find(|(held, _)| *held == key) else {
        panic!("{key} is not in WINDOW_SAID");
    };
    said
}

/// Every entry once, in order, so that a lookup finds the one meant.
#[test]
fn the_window_s_words_are_held_once_each() {
    assert!(WINDOW_SAID.windows(2).all(|pair| pair[0].0 < pair[1].0));
}

#[test]
fn the_texts_said_as_they_stand_are_the_window_s() {
    for (key, text) in [
        ("AF_RISK", AF_RISK),
        ("AF_UNTIL", AF_UNTIL),
        ("AF_UNTIL_LISTED", AF_UNTIL_LISTED),
        ("ALL_FULL", ALL_FULL),
        ("CALIBRATE_FIRST_WHY", CALIBRATE_FIRST_WHY),
        ("CALIBRATE_TITLE", CALIBRATE_TITLE),
        ("CALIBRATION_LOUD", CALIBRATION_LOUD),
        ("CALIBRATION_WHAT", CALIBRATION_WHAT),
        ("CARD_REFUSED", CARD_REFUSED),
        ("COLUMN_DUTY", COLUMN_DUTY),
        ("COLUMN_ID", COLUMN_ID),
        ("COLUMN_NAME", COLUMN_NAME),
        ("COLUMN_VALUE", COLUMN_VALUE),
        ("CONNECTION_DROPPED", CONNECTION_DROPPED),
        ("CONSENT_GIVEN_WHY", CONSENT_GIVEN_WHY),
        ("CONSENT_QUESTION", CONSENT_QUESTION),
        ("CONSENT_WAITING", CONSENT_WAITING),
        ("EC_RISK", EC_RISK),
        ("EVENT_LOG_ALWAYS", EVENT_LOG_ALWAYS),
        ("EVENT_LOG_REST", EVENT_LOG_REST),
        ("HANDED_BACK", HANDED_BACK),
        ("LOG_NO_FILE", LOG_NO_FILE),
        ("NONE_FOLLOWED", NONE_FOLLOWED),
        ("NONE_FOLLOWED_ASK", NONE_FOLLOWED_ASK),
        ("OUTPUT", OUTPUT),
        ("PROTOCOL_VERSION", PROTOCOL_VERSION),
        ("PROVE_FIRST_WHY", PROVE_FIRST_WHY),
        ("RESULT_START", RESULT_START),
        ("RESULT_STOP", RESULT_STOP),
        ("RULE_HOLDS_NOTHING", RULE_HOLDS_NOTHING),
        ("RULE_UNARMED", RULE_UNARMED),
        ("SERVICE_BIOS", SERVICE_BIOS),
        ("SEVERAL_FOLLOWED", SEVERAL_FOLLOWED),
        ("SMU_RISK", SMU_RISK),
        ("SMU_UNTIL", SMU_UNTIL),
        ("START_TYPE_AUTOMATIC", START_TYPE_AUTOMATIC),
        ("START_TYPE_DISABLED", START_TYPE_DISABLED),
        ("START_TYPE_MANUAL", START_TYPE_MANUAL),
        ("STILL_WHY", STILL_WHY),
        ("UNPROVEN_REFUSED", UNPROVEN_REFUSED),
        ("UNREACHABLE", UNREACHABLE),
        ("WHICH_TACHOMETER", WHICH_TACHOMETER),
    ] {
        held(key, text);
    }
}

/// Led in or gone on with words of this program's: the window's part is in
/// them.
#[test]
fn the_texts_said_with_words_of_this_program_s_hold_the_window_s() {
    for (key, text) in [
        ("CHANGED_ELSEWHERE", CHANGED_ELSEWHERE),
        ("CONSENT_REFUSED", CONSENT_REFUSED),
        ("UNCHECKABLE_REFUSED", UNCHECKABLE_REFUSED),
        ("EVENT_LOG_WHAT", EVENT_LOG_WHAT),
        ("LOG_LEVEL_OVERRIDDEN", LOG_LEVEL_OVERRIDDEN),
        ("STALE_LEGEND", STALE_LEGEND),
        ("START_AUTOMATIC", START_AUTOMATIC),
        ("START_DISABLED", START_DISABLED),
    ] {
        held_in(key, text);
    }
    held_in("config_sealed", &config_sealed_of("unreadable", None));
    held_in("config_sealed_why", &config_sealed_of("unreadable", None));
    let kept = config_sealed_of("too_new", Some(1_800_000_000));
    held_in("config_too_new", &kept);
    held_in("config_too_new_why(2, 1)", &kept);
    held_in("config_too_new_why(kept)", &kept);
    held_in(
        "config_too_new_why(none kept)",
        &config_sealed_of("too_new", None),
    );
    held_in(
        "rule_handover(92, 0, 82)",
        &emergency(&a_rule("throttle", 0.0)),
    );
    held_in(
        "rule_handover(92, 3, 82)",
        &emergency(&a_rule("throttle", 3.0)),
    );
    for code in [
        "driver_unavailable",
        "driver_outdated",
        "driver_untrusted",
        "driver_certificate_new",
        "driver_library_outdated",
        "driver_too_new",
        "no_mainboard_chip",
        "emergency_unarmed",
        "unguarded",
        "data_directory_unsafe",
    ] {
        held_in(&format!("warning({code})"), &warning(code));
    }
}

/// ADR-0269: a refused library is said by what helps - the command that
/// installs PawnIO again for the replaced file and the older library, an update
/// of HardwareCockpit and not that command for a certificate this build does
/// not know yet.
#[test]
fn a_refused_library_is_said_by_what_helps() {
    for code in ["driver_untrusted", "driver_library_outdated"] {
        assert!(
            warning(code).ends_with("hwcockpit driver install"),
            "{}",
            warning(code)
        );
    }
    let renewed = warning("driver_certificate_new");
    assert!(
        renewed.ends_with("Remedy: update HardwareCockpit."),
        "{renewed}"
    );
    assert!(!renewed.contains("hwcockpit driver install"), "{renewed}");
    assert!(warning("driver_library_outdated").contains("Renew with:"));
}

/// The line "Konfiguration" for a status sealed by `code`.
fn config_sealed_of(code: &str, kept: Option<u64>) -> String {
    let status = SystemStatus {
        config_sealed: Some(code.to_owned()),
        config_too_new: Some(hwcockpit_ipc::ConfigTooNew {
            found: 2,
            known: 1,
            kept,
            kept_format: kept.map(|_| 1),
        }),
        ..a_status(None)
    };
    config_sealed(&status).unwrap_or_default()
}

#[test]
fn the_switches_are_said_in_the_window_s_words() {
    for on in [true, false] {
        held(&format!("af_changed({on})"), English.af_changed(on));
        held(&format!("ec_changed({on})"), English.ec_changed(on));
        held(&format!("smu_changed({on})"), English.smu_changed(on));
        held(
            &format!("event_log_changed({on})"),
            English.event_log_changed(on),
        );
    }
    for (state, reason) in [
        ("off", None),
        ("reading", None),
        ("unlisted", None),
        ("no_interface", Some("access_denied")),
        ("no_interface", Some("failed")),
        ("no_interface", Some("no_class")),
        ("no_interface", Some("no_instance")),
    ] {
        held(
            &format!("af_state({state}, {reason:?})"),
            &af_state(state, reason, false),
        );
    }
    for reason in ["failed", "no_answer"] {
        for listed in [false, true] {
            held(
                &format!("af_state(stopped, {reason}, {listed})"),
                &af_state("stopped", Some(reason), listed),
            );
        }
    }
    for (state, reason) in [
        ("off", None),
        ("reading", None),
        ("no_driver", None),
        ("unlisted", None),
        ("stopped", Some("bank_not_restored")),
        ("stopped", Some("no_answer")),
    ] {
        held(
            &format!("ec_state({state}, {reason:?})"),
            &ec_state(state, reason),
        );
    }
    for (state, reason) in [
        ("off", None),
        ("reading", None),
        ("no_driver", None),
        ("unlisted", None),
        ("unknown_version", None),
        ("implausible", Some("memory_clock")),
        ("implausible", Some("memory_speed_unknown")),
        ("stopped", Some("code_name")),
        ("stopped", Some("no_table")),
        ("stopped", Some("version_moved")),
    ] {
        held(
            &format!("smu_state({state}, {reason:?})"),
            &smu_state(state, reason),
        );
    }
}

#[test]
fn a_proof_run_is_said_in_the_window_s_words() {
    for (code, control, which) in [
        ("before", CHIP, "chip"),
        ("before", DEVICE, "device"),
        ("driven", CHIP, "chip"),
        ("handing_back", CHIP, "chip"),
        ("handing_back", DEVICE, "device"),
        ("returning", CHIP, "chip"),
        ("returning", DEVICE, "device"),
    ] {
        held(
            &format!("proof_part({code}, {which})"),
            proof_part(code, control).unwrap_or_default(),
        );
    }
    held("proof_passed_why(chip)", proof_passed_why(CHIP));
    held("proof_passed_why(device)", proof_passed_why(DEVICE));
    for (code, control, which) in [
        ("did_not_move", CHIP, "chip"),
        ("did_not_move", DEVICE, "device"),
        ("did_not_return", CHIP, "chip"),
        ("did_not_return", DEVICE, "device"),
        ("not_as_found", CHIP, "chip"),
        ("not_as_found", DEVICE, "device"),
        ("not_stored", CHIP, "chip"),
    ] {
        held(
            &format!("proof_problem({code}, {which})"),
            &proof_problem(code, control),
        );
    }
    for (reason, control, which) in [
        ("driven", CHIP, "chip"),
        ("driven", DEVICE, "device"),
        ("foreign", CHIP, "chip"),
        ("no_chip", CHIP, "chip"),
        ("not_ready", CHIP, "chip"),
        ("pump_runs_high", CHIP, "chip"),
        ("pump_runs_high", DEVICE, "device"),
    ] {
        let refusal = a_refusal(
            "unsupported",
            Some(json!({ "reason": reason, "control": control })),
        );
        held(
            &format!("proof_refused({reason}, {which})"),
            &refusal_of(&refusal),
        );
    }
}

fn refusal_of(error: &RpcError) -> String {
    refusal(error)
}

#[test]
fn the_refusals_are_said_in_the_window_s_words() {
    for reason in [
        "pump",
        "pump_not_ruled_out",
        "emergency_unarmed",
        "unguarded",
        "data_directory_unsafe",
        "state_unreadable",
        "no_speed_sensor",
        "not_writable",
    ] {
        held(
            &format!("calibration_refusal(unsupported, {reason})"),
            &refusal(&a_refusal("unsupported", Some(json!({ "reason": reason })))),
        );
    }
    held(
        "calibration_refusal(busy, x)",
        &refusal(&a_refusal("busy", Some(json!({ "calibrating": "x" })))),
    );
    held("another_running", &refusal(&a_refusal("busy", None)));
    held(
        "calibration_refusal(invalid_params)",
        &refusal(&a_refusal("invalid_params", None)),
    );
    held(
        "all_full_refusal(unsupported, not_unreadable)",
        English.full_speed_not_unreadable(),
    );
    for code in [
        "cancelled",
        "disconnected",
        "no_speed_reading",
        "never_turned",
        "emergency",
        "source_lost",
        "stall_full",
        "out_of_budget",
        "does_not_follow",
        "write_failed",
        "not_stored",
        "machine_woke",
        "rescanned",
        "stopping",
        "lost",
    ] {
        held(
            &format!("calibration_problem({code})"),
            &calibration_problem(code),
        );
    }
    // The one the window words for itself, said of this program's session.
    assert_eq!(
        calibration_problem("lease_expired"),
        "The session did not check in with the service for more than 10 s."
    );
}

#[test]
fn the_status_is_said_in_the_window_s_words() {
    for code in [
        "starting",
        "no_writable_control",
        "no_control",
        "nothing_assigned",
        "emergency_unarmed",
        "unguarded",
        "data_directory_unsafe",
        "state_unreadable",
        "emergency_source_lost",
        "released",
    ] {
        held(
            &format!("holding({code})"),
            &regulating(&a_status(Some(code))),
        );
    }
    held("holding(None)", &regulating(&a_status(None)));
    held(
        "regulating",
        &regulating(&SystemStatus {
            regulating: true,
            ..a_status(None)
        }),
    );
    held(
        "bus_busy_why(lpc/nct6798d)",
        &bus_busy(&["lpc/nct6798d".to_owned()]),
    );
    held("right(Read)", &rights(&[Right::Read]));
    held("right(Operate)", &rights(&[Right::Operate]));
    held("right(Manage)", &rights(&[Right::Manage]));
    held_in(
        "RULE_HOLDS_NOTHING",
        &rule(
            &a_rule("throttle", 3.0),
            &SystemStatus {
                emergency_state: "active".to_owned(),
                emergency_controls: Some(0),
                ..a_status(None)
            },
        ),
    );
}

#[test]
fn the_alarms_are_said_in_the_window_s_words() {
    for code in [
        "emergency",
        "pump_stopped",
        "fan_stopped",
        "emergency_source_lost",
        "sensor_failed",
        "foreign_writer",
        "bus_held",
        "control_undriveable",
        "state_unreadable",
    ] {
        for source in [Some("x"), None] {
            let key = format!("alarm_title({code}, {})", source.unwrap_or("None"));
            if WINDOW_SAID.iter().any(|(held, _)| *held == key) {
                let line = alarm(&an_alarm(code, "active_acknowledged", source), 0);
                held_in(&key, &line);
            }
        }
    }
    let line = alarm(&an_alarm("fan_stopped", "active_acknowledged", None), 0);
    assert!(line.starts_with(said("alarm_rank(high)")), "{line}");
    assert!(line.ends_with(said("alarm_acknowledged")), "{line}");
    held(
        "overview_alarms_waiting(2)",
        &alarm_counts(&[
            an_alarm("fan_stopped", "active_unacknowledged", None),
            an_alarm("pump_stopped", "active_unacknowledged", None),
        ]),
    );
    held(
        "overview_alarms_open(1)",
        &alarm_counts(&[an_alarm("fan_stopped", "active_acknowledged", None)]),
    );
}

#[test]
fn the_reason_of_a_duty_is_said_in_the_window_s_words() {
    for (code, duty, control) in [
        ("curve", None, "lpc"),
        ("manual", None, "lpc"),
        ("blind", None, "lpc"),
        ("blind", None, "hid"),
        ("blind", Some(45.0), "lpc"),
        ("implausible", None, "lpc"),
        ("implausible", Some(45.0), "hid"),
        ("hardware", None, "lpc"),
        ("hardware", None, "hid"),
        ("emergency", Some(100.0), "lpc"),
        ("calibration", Some(30.0), "lpc"),
        ("foreign", None, "lpc"),
        ("foreign", None, "hid"),
        ("foreign_unreturned", None, "lpc"),
        ("foreign_unreturned", None, "hid"),
        ("undriveable", None, "lpc"),
        ("undriveable", Some(100.0), "lpc"),
        ("undriveable_unreached", None, "hid"),
        ("source_lost", None, "hid"),
        ("source_lost", Some(100.0), "lpc"),
        ("all_full", Some(100.0), "lpc"),
        ("stall_full", Some(100.0), "lpc"),
        ("stall_full", None, "hid"),
    ] {
        let output = if control == "lpc" { CHIP } else { DEVICE };
        let key = format!(
            "reason({code}, {}, {control})",
            duty.map_or_else(|| "None".to_owned(), |duty: f32| format!("{duty:.0}"))
        );
        held(&key, &reason(code, duty, output));
    }
}

#[test]
fn the_receipts_of_the_configuration_are_the_window_s() {
    held("too_new(None)", &too_new(None));
    held("newer_file(2, 1)", &too_new(Some((2, 1))));
    held("imported_kept()", &imported(&[]));
    held(
        "imported_kept(general.log_level)",
        &imported(&["general.log_level".to_owned()]),
    );
    held(
        "imported_kept(safety, security)",
        &imported(&["safety".to_owned(), "security".to_owned()]),
    );
    held(
        "exported(C:/x.json)",
        &English.exported(Path::new("C:/x.json")),
    );
    held("log_level_name(Error)", log_level(LogLevel::Error));
    held("log_level_name(Warn)", log_level(LogLevel::Warn));
    held("log_level_name(Info)", log_level(LogLevel::Info));
    held("log_level_name(Debug)", log_level(LogLevel::Debug));
    held(
        "log_level_changed(Warn)",
        &English.log_level_changed(LogLevel::Warn),
    );
    held(
        "start_type_changed(automatic)",
        &English.start_type_changed(START_TYPE_AUTOMATIC),
    );
    held("detailed_load", English.tick_load());
    held("detailed_firmware", English.tick_firmware());
    held("detailed_registers", English.tick_registers());
}

/// A moment the way the window's English writes it for Britain: the day
/// first, strokes between, the 24-hour clock - or in UTC, and said so.
#[test]
fn a_moment_is_written_day_first_with_strokes() {
    let said = moment(1_800_000_000);
    if said.ends_with(" UTC") {
        assert_eq!(said, "2027-01-15 08:00 UTC");
    } else {
        let (date, time) = said.split_once(", ").expect("a date and a time");
        assert_eq!(date.split('/').count(), 3, "{said}");
        assert!(date.ends_with("/2027"), "{said}");
        assert_eq!(time.len(), 5, "{said}");
    }
}

/// The help in English, with the command words as they are typed.
#[test]
fn the_usage_is_english() {
    let lines = usage();
    assert_eq!(
        lines.first().map(String::as_str),
        Some("HardwareCockpit – command line")
    );
    assert!(
        lines
            .iter()
            .any(|line| line == "  calibrate <output> [--tachometer <sensor>]")
    );
    assert!(
        lines
            .iter()
            .any(|line| line.starts_with("Exit codes: 0 fine, 1 failure, 2 usage"))
    );
}
