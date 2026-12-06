// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Everything the command line prints, in German and in English (NF-012,
//! ADR-0240), and the turning of what the service says into what a person
//! reads.
//!
//! The service reports language-neutral codes; every surface that shows them
//! to a person translates (NF-012, `docs/02-architecture/ipc.md`). This is that
//! translation for the command line.
//!
//! A code with no words for it is printed as it stands. An unfamiliar code
//! from a newer service is still information, and swallowing it would turn a
//! service that has something to say into one that appears to have nothing.
//!
//! # A catalogue per language, and the type says each is whole
//!
//! [`Words`] is the list of everything said, in the shape the window's
//! catalogue has (ADR-0107; `crates/hwcockpit-ui/src/words.rs`). Each language
//! is a type that implements it - [`de::German`], [`en::English`] - and no
//! text has a default, so a catalogue that leaves one out does not compile.
//! A text is a method: a constant one returns `&'static str`, a sentence
//! about something is a function of what it is about. The comments about
//! the wording stand beside the German texts (`de.rs`).
//!
//! What is the same in every language stands here once: how a reading is
//! written with its unit, the order of the alarms, the span of a duration.
//!
//! # Which catalogue
//!
//! Chosen once at the start, before the first word ([`speak`], from
//! `crate::language`), and asked of by every command through [`speech`]. Kept
//! per thread, as German until somebody says otherwise: the command line
//! speaks on its one thread, and each test on its own, so a test that asks
//! for English does not change what the next one reads.
//!
//! # The window's words
//!
//! Where the command line says what the window says, it says it in the
//! window's words, word for word (decided on 2026-10-12) - in German the
//! window's German catalogue, in English its English one
//! (`crates/hwcockpit-ui/src/words/de.rs`, `en.rs`); a name in brackets
//! beside a text of the window's is the method there that says it. The
//! tests hold each such text to what the catalogue said on 2026-11-14 - the
//! German ones by `WINDOW_SAID` in `de.rs`, the English ones by
//! `WINDOW_SAID` in `en/tests.rs` -, so that a change on this side is not
//! made unnoticed. The two had drifted apart: until 2026-10-12 this program
//! said "läuft" where the window says "regelt", "die Hardware" for "das
//! BIOS", "Regelausgang" for "Ausgang" - and printed the code where the
//! window has a sentence, "nein (no_control)".
//!
//! What stays the command line's own is its shape: a column of labels, one
//! line per fact, no markup, the identifier where the window shows a name, a
//! span where the window shows a time of day, a decimal point where the
//! window writes a comma (`reading`), in either language. And what only it
//! says: how to call it, and where on a console to look next. A sentence of
//! the window's that speaks of the window is not taken as it stands, because
//! here it would not be true.
//!
//! The command words stay English in both languages (since 2026-10-21): a
//! script reads the same command in every language, and the exit codes are
//! the part of the output that stays put.
//!
//! # The dash
//!
//! Two halves of a line are joined by the window's dash, " – " (U+2013), and
//! no longer by a hyphen. Nothing had said the hyphen was meant: no comment,
//! no test, and this program sets no code page. It has written that very
//! dash since its first day, 2026-09-20 - the first line of `usage`, and
//! `reading` for a value that is missing - and the quotes „…“ since the day
//! after. Looked at on 2026-10-12: `hwcockpit help` run in a console of its
//! own, set to code page 850 and then 437, leaves U+2013, U+201E, U+201C and
//! U+00FC in that console's buffer, each as itself; through a pipe all four
//! leave as UTF-8. So the dash arrives wherever "Lüfter" arrives. What a
//! console draws for it is its font's business, as it is for „ and “ - and
//! for the English quotes “ ” and the apostrophe ’, which the window's
//! English catalogue writes and this one with it.

mod de;
mod en;

use std::cell::Cell;
use std::fmt::Display;
use std::path::Path;
use std::time::Duration;

use hwcockpit_config::{Config, ExternalKind, FloorChange, LogLevel};
use hwcockpit_ipc::{
    Alarm, DriverInfo, EmergencyInfo, Frame, GraphicsInfo, Layout, ProcessorInfo, Right, RpcError,
    SystemStatus, ValueState, WindowsInfo,
};
use hwcockpit_platform::desktop::language::Language;
use hwcockpit_platform::scm::StartType;

pub(crate) use self::de::German;
pub(crate) use self::en::English;
use crate::report::Ended;

thread_local! {
    /// The language this thread speaks: German until [`speak`] says
    /// otherwise.
    static SPOKEN: Cell<Language> = const { Cell::new(Language::German) };
}

/// Has this thread speak `language` from now on.
pub(crate) fn speak(language: Language) {
    SPOKEN.set(language);
}

/// The catalogue of the language this thread speaks.
pub(crate) fn speech() -> &'static dyn Words {
    match SPOKEN.get() {
        Language::German => &German,
        Language::English => &English,
    }
}

/// A label in the column of `hwcockpit status`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Label {
    Service,
    SignedIn,
    Regulation,
    Configuration,
    BusBusy,
    Undriveable,
    AllFull,
    Waiting,
    ProveFirst,
    StandingStill,
    CalibrateFirst,
    Profile,
    Uptime,
    Cycles,
    Driver,
    Windows,
    Chips,
    Chip,
    Processor,
    Graphics,
    Rule,
    Alarms,
    Alarm,
    Note,
}

/// What only a session with a certain right may do, as a refusal names it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Deed {
    /// `config backups`: "Verwalten".
    Backups,
    /// `config reload`: "Verwalten".
    Reload,
    /// `full-speed`: "Verwalten".
    FullSpeed,
    /// `log-level <level>`: "Verwalten".
    LogLevel,
    /// A switch of [`Switch`] changed: "Verwalten".
    Switch(Switch),
    /// `external allow|deny|revoke`: "Bedienen".
    Programs,
    /// `floor`, where it takes a floor away: "Verwalten" (ADR-0263).
    Floor,
    /// `consent`, where it is a new consent: "Verwalten" (ADR-0262).
    Consent,
    /// `consent <chip> <output>`, where it is a new consent to one output
    /// nothing can check beforehand: "Verwalten" (ADR-0252).
    OutputConsent,
    /// `prove`, where it is the first run of what it proves on this
    /// machine's model: "Verwalten" (ADR-0262).
    Prove,
}

/// A switch of the service's configuration the command line shows and sets.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Switch {
    /// The Windows event log (`event-log`).
    EventLog,
    /// The embedded controller's sensors (`embedded-controller`, ADR-0181).
    EmbeddedController,
    /// The processor's SMU table (`smu-table`, ADR-0183).
    SmuTable,
    /// The notebook's fans through the ASUS firmware (`asus-fans`, ADR-0185).
    AsusFans,
}

/// Everything the command line says, in one language. Each method's comment
/// says where the text stands; how it is worded and why stands beside the
/// German text (`de.rs`).
pub(crate) trait Words {
    // Pieces every command uses.

    /// A moment the service gave in seconds since the Unix epoch, as this
    /// machine's clock reads it, to the minute.
    fn moment(&self, seconds: u64) -> String;

    // Calling it wrong.

    /// A first word this program does not know.
    fn unknown_command(&self, word: &str) -> String;
    /// A switch a command does not take.
    fn unknown_option(&self, flag: &str) -> String;
    /// A second word a command does not take, and the ones it does.
    fn unknown_subcommand(&self, word: &str, possible: &[&str]) -> String;
    /// A value `on`/`off` that is neither.
    fn unknown_value(&self, word: &str, possible: &[&str]) -> String;
    /// A log level that is none.
    fn unknown_log_level(&self, word: &str, possible: &[&str]) -> String;
    /// A start type that is none.
    fn unknown_start_type(&self, word: &str, possible: &[&str]) -> String;
    /// A flag of `report` that is none.
    fn unknown_flag(&self, word: &str, possible: &[&str]) -> String;
    /// An argument too many.
    fn extra_argument(&self, extra: &str) -> String;
    /// The lines of `hwcockpit help`.
    fn usage(&self) -> Vec<String>;

    // Rights and elevation.

    /// The rights of a session, in a line.
    fn rights(&self, rights: &[Right]) -> String;
    /// That only a session with the right for it may do `deed`.
    fn needs_right(&self, deed: Deed) -> String;
    /// How to get the right "Verwalten" and try again: with the command to
    /// repeat, or without.
    fn then_as_administrator(&self, command: Option<&str>) -> String;
    /// That Windows wants administrator rights for what was asked.
    fn needs_administrator(&self) -> &'static str;
    /// How to get them and repeat `command`.
    fn as_administrator(&self, command: &str) -> String;

    // The conversation with the service.

    /// The first line of a panic's report.
    fn internal_error(&self) -> &'static str;
    /// Said where the service is not there.
    fn unreachable(&self) -> &'static str;
    /// And how to look.
    fn unreachable_check(&self) -> &'static str;
    /// Something else answers on the service's pipe.
    fn untrusted(&self) -> &'static str;
    /// Which process answered, and which runs the service.
    fn untrusted_other(&self, server: u32, service: u32) -> String;
    /// No service runs, and still something answers.
    fn untrusted_unregistered(&self) -> &'static str;
    /// Nothing was sent nor believed.
    fn untrusted_nothing_sent(&self) -> &'static str;
    /// The service did not answer in time.
    fn timeout(&self, within: Duration) -> String;
    /// The service refused, and why.
    fn refused_by_service(&self, why: &str) -> String;
    /// Why the service refused, in words.
    fn refusal(&self, error: &RpcError) -> String;
    /// The connection dropped.
    fn connection_dropped(&self) -> &'static str;
    /// The service answered something this program does not understand.
    fn not_understood(&self) -> &'static str;
    /// The configuration kept changing under a command that wanted to store.
    fn changed_elsewhere(&self) -> &'static str;

    // `hwcockpit status`.

    /// A label of the status's column.
    fn label(&self, label: Label) -> &'static str;
    /// The line "Dienst": connected, to what.
    fn connected(&self, service: &str, protocol: u32) -> String;
    /// The line "Regelung".
    fn regulating(&self, status: &SystemStatus) -> String;
    /// The line "Konfiguration", while the service cannot write it.
    fn config_sealed(&self, status: &SystemStatus) -> Option<String>;
    /// The line "Bus belegt".
    fn bus_busy(&self, prefixes: &[String]) -> String;
    /// The line "Nicht steuerbar".
    fn undriveable(&self, controls: &[String]) -> String;
    /// The line "Alle auf 100 %".
    fn all_full(&self) -> &'static str;
    /// The line "Wartet".
    fn awaiting_consent(&self, controls: &[String]) -> String;
    /// The line "Wartet" for the outputs nothing can check beforehand, which
    /// wait for a consent of their own (ADR-0252).
    fn uncheckable(&self, controls: &[String]) -> String;
    /// The line "Erst nachweisen".
    fn unproven(&self, controls: &[String]) -> String;
    /// The line "Steht still".
    fn frozen(&self, sources: &[String]) -> String;
    /// The line "Erst kalibrieren".
    fn unchecked(&self, controls: &[String]) -> String;
    /// The line "Treiber".
    fn driver(&self, driver: &DriverInfo) -> String;
    /// The line "Windows".
    fn windows(&self, windows: &WindowsInfo) -> String;
    /// The line "Chips" without a chip.
    fn no_chip(&self) -> &'static str;
    /// Whether a chip may be written, on its line.
    fn writable(&self, writable: bool) -> &'static str;
    /// The line "Prozessor".
    fn processor(&self, processor: &ProcessorInfo) -> String;
    /// A line "Grafik".
    fn graphics(&self, graphics: &GraphicsInfo) -> String;
    /// The line "Notfallregel".
    fn rule(&self, rule: &EmergencyInfo, status: &SystemStatus) -> String;
    /// The line "Notfallregel" where the service reports no rule.
    fn rule_unarmed(&self) -> &'static str;
    /// The line "Alarme".
    fn alarm_counts(&self, alarms: &[Alarm]) -> String;
    /// A line "Alarm".
    fn alarm(&self, alarm: &Alarm, now: u64) -> String;
    /// A line "Hinweis".
    fn warning(&self, code: &str) -> String;

    // `hwcockpit sensors` and `hwcockpit watch`.

    /// No frame arrived.
    fn no_reading(&self) -> &'static str;
    /// The headings of the two tables.
    fn column_id(&self) -> &'static str;
    fn column_name(&self) -> &'static str;
    fn column_value(&self) -> &'static str;
    fn column_duty(&self) -> &'static str;
    /// What HardwareCockpit regulates, as the table of outputs heads it.
    fn output(&self) -> &'static str;
    /// Why a duty was applied, at the output it was applied to.
    fn reason(&self, code: &str, duty: Option<f32>, control: &str) -> String;
    /// The legend under a table with a stale value.
    fn stale_legend(&self) -> &'static str;
    /// Ctrl+C cannot be caught.
    fn ctrl_c_hard(&self) -> &'static str;
    /// The heading of the watch's first column.
    fn cycle(&self) -> &'static str;
    /// The hardware changed under a watch.
    fn hardware_changed(&self) -> &'static str;

    // `hwcockpit version`.

    /// The protocol's version, by its name.
    fn protocol_version(&self) -> &'static str;
    /// This build.
    fn build(&self, commit: &str, committed: &str) -> String;
    /// The service's build and protocol.
    fn service_version(&self, server: &str, protocol: u32) -> String;
    /// No service to ask.
    fn service_unreachable_short(&self) -> &'static str;

    // `hwcockpit sensors refresh`.

    /// Only "Bedienen" may rescan, and what this session has.
    fn rescan_needs_operate(&self, rights: &[Right]) -> String;
    /// A rescan has begun.
    fn rescanning(&self) -> String;
    /// It did not end in time.
    fn rescan_late(&self, seconds: u64) -> String;
    /// What was found.
    fn rescanned(&self, sensors: usize, outputs: usize) -> String;
    /// The marks of what came and went, padded to one width.
    fn came(&self) -> &'static str;
    fn went(&self) -> &'static str;
    /// Nothing came or went.
    fn same_hardware(&self) -> &'static str;

    // A run on one output: calibrating, identifying, proving.

    /// The output is missing from the call.
    fn which_output(&self) -> String;
    /// `--tachometer` without its sensor.
    fn tachometer_missing(&self) -> &'static str;
    /// Ctrl+C cancels and hands the fan back.
    fn ctrl_c_cancels(&self) -> &'static str;
    /// Ctrl+C cannot be caught, and what the service does then.
    fn ctrl_c_hard_fan(&self) -> &'static str;
    /// The service did not confirm a cancel.
    fn cancel_unconfirmed(&self) -> &'static str;
    /// A calibration has begun.
    fn calibrating(&self, control: &str, tachometer: &str) -> String;
    /// What a calibration does, and its warning.
    fn calibration_what(&self) -> &'static str;
    fn calibration_loud(&self) -> &'static str;
    /// The two headings over the calibration's measurements.
    fn duty_column(&self) -> &'static str;
    fn speed_column(&self) -> &'static str;
    /// No sensor named or paired: the one the hardware names.
    fn candidate_named(&self, candidate: &str) -> String;
    fn candidate_used(&self) -> &'static str;
    /// No sensor anywhere: the window's question, and how to answer it.
    fn which_tachometer(&self) -> &'static str;
    fn name_tachometer(&self) -> &'static str;
    /// A calibration's result.
    fn calibration_stored(&self) -> &'static str;
    fn result_start(&self) -> &'static str;
    fn result_stop(&self) -> &'static str;
    fn speed_label(&self) -> &'static str;
    fn rpm_range(&self, low: u32, high: u32) -> String;
    fn points_label(&self) -> &'static str;
    fn paired_label(&self) -> &'static str;
    fn done(&self) -> &'static str;
    /// A calibration that ended without a result, and why.
    fn calibration_failed(&self, problem: Option<&str>) -> String;
    /// The fan is back, nothing stored.
    fn handed_back(&self) -> &'static str;
    /// An identification has begun.
    fn identify_running(&self, control: &str, high: f32, low: f32, watching: usize) -> String;
    fn identify_takes(&self) -> &'static str;
    /// An identification that ended without a result, and why.
    fn identify_failed(&self, problem: Option<&str>) -> String;
    /// Nothing followed, and what looks alike from here.
    fn identify_none(&self) -> Vec<String>;
    /// One sensor followed, and at which speeds.
    fn followed(&self, sensor: &str) -> String;
    fn followed_rpm(&self, high: f32, low: f32) -> String;
    /// Several followed.
    fn several_followed(&self) -> &'static str;
    /// Nothing was stored.
    fn nothing_stored(&self) -> &'static str;
    /// How the answer becomes a pairing, before the command.
    fn pair_by_calibrating(&self) -> &'static str;
    /// What is said once a proof run is agreed to.
    fn proof_opening(&self, control: &str, tachometer: &str, duty: f32) -> [String; 3];
    /// A part of a proof run, as it begins.
    fn proof_part(&self, code: &str, control: &str) -> Option<&'static str>;
    /// What a passed proof measured.
    fn proof_passed(&self, before: f32, driven: f32, after: f32, control: &str) -> String;
    /// What a passed proof means.
    fn proof_passed_why(&self, control: &str) -> &'static str;
    /// Why a proof did not pass.
    fn proof_problem(&self, code: &str, control: &str) -> String;
    /// The line of a pass, with what it measured.
    fn proof_passed_line(&self, measured: &str) -> String;
    /// The line of a failure, with why where known.
    fn proof_failed(&self, why: Option<&str>) -> String;
    /// Where the run's record lies.
    fn proof_record(&self, file: &str) -> String;

    // `hwcockpit consent`.

    fn which_chip(&self) -> &'static str;
    fn consent_question(&self) -> &'static str;
    fn consented(&self, chip: &str) -> String;
    fn consent_given_why(&self) -> &'static str;
    /// `consent <chip> <output>` (ADR-0252): what it agrees to, said with
    /// both reasons, as the command line does not know which one holds, and
    /// what follows from it.
    fn output_consent_question(&self) -> &'static str;
    fn output_consent_given_why(&self) -> &'static str;

    // `hwcockpit config`.

    /// The file of `config <verb>` is missing.
    fn file_name_missing(&self, command: &str) -> String;
    /// `reload` takes no file.
    fn reload_takes_nothing(&self, extra: &str) -> String;
    /// The copies the service keeps.
    fn backups_none(&self) -> &'static str;
    fn backups_heading(&self) -> &'static str;
    fn revision(&self, revision: u64) -> String;
    fn backup_damaged(&self) -> &'static str;
    fn backup_holds(&self, curves: usize, profiles: usize) -> String;
    fn backup_format(&self, format: u32) -> String;
    /// A file that could not be made, opened, read or understood.
    fn not_json_writable(&self) -> &'static str;
    fn not_written(&self, file: &Path, error: &dyn Display) -> String;
    fn not_opened(&self, file: &Path, error: &dyn Display) -> String;
    fn not_read(&self, file: &Path, error: &dyn Display) -> String;
    fn not_json(&self, file: &Path, error: &dyn Display) -> String;
    fn too_large(&self, file: &Path, size: u64, most: u64) -> String;
    fn not_a_config(&self, file: &Path, error: &dyn Display) -> String;
    /// What a configuration holds, in a line.
    fn contents(&self, config: &Config) -> String;
    /// An export's receipt, its revision and what an export leaves out.
    fn exported(&self, file: &Path) -> String;
    fn export_revision(&self, revision: u64, contents: &str) -> String;
    fn exported_without_accounts(&self) -> &'static str;
    /// What an import is about to store, and its receipt.
    fn importing(&self, file: &Path, contents: &str) -> String;
    fn imported(&self, kept: &[String]) -> String;
    fn now_revision(&self, revision: u64) -> String;
    fn log_level_kept(&self, level: LogLevel, rights: &[Right]) -> String;
    fn not_imported(&self, file: &Path) -> String;
    /// A reload's receipt, and its refusals.
    fn reloaded(&self, revision: u64) -> String;
    fn nothing_to_reload(&self) -> &'static str;
    fn reload_refused(&self) -> &'static str;
    fn previous_config_holds(&self) -> &'static str;
    /// A check's findings.
    fn would_be_invalid(&self, file: &Path) -> String;
    fn invalid_here(&self, file: &Path) -> String;
    fn valid(&self, file: &Path, contents: &str) -> String;
    /// A file of a newer build.
    fn too_new(&self, versions: Option<(u32, u32)>) -> String;
    /// The service only warns, and the switch that stores all the same.
    fn only_warnings(&self, switch: &str) -> String;

    // `hwcockpit history export`.

    fn history_verb_missing(&self) -> &'static str;
    fn history_file_missing(&self) -> &'static str;
    fn no_sensors(&self) -> &'static str;
    fn no_sensor_with(&self, prefix: &str) -> String;
    /// The receipt, with the span in UTC where there is one.
    fn history_written(
        &self,
        sensors: usize,
        moments: usize,
        file: &Path,
        span: Option<(&str, &str)>,
    ) -> String;

    // `hwcockpit report`.

    fn seconds_missing(&self, flag: &str) -> String;
    fn detailed_only(&self, flag: &str) -> String;
    fn not_a_duration(&self, value: &str, most: u32) -> String;
    fn report_right_missing(&self) -> &'static str;
    fn report_busy(&self) -> &'static str;
    fn report_empty(&self) -> &'static str;
    fn report_written(&self, file: &Path) -> String;
    fn report_read_first(&self) -> &'static str;
    fn detailed_written(&self, file: &Path) -> String;
    fn service_program_missing(&self, folder: &Path, installed: &str, built: &str) -> String;
    /// How a detailed run ended, a line at a time: `waited` is how long it
    /// was waited for, `left` whether its file is there.
    fn detailed_ended(&self, ended: Ended, waited: &str, out: &Path, left: bool) -> Vec<String>;
    /// What is said before a detailed run: how long it measures.
    fn detailed_announced(&self, length: &str) -> String;
    /// The ticks' names, as the window's report card has them, and what each
    /// does.
    fn tick_load(&self) -> &'static str;
    fn tick_load_risk(&self) -> &'static str;
    fn tick_firmware(&self) -> &'static str;
    fn tick_firmware_risk(&self) -> &'static str;
    fn tick_registers(&self) -> &'static str;
    fn tick_registers_risk(&self) -> &'static str;
    fn no_ticks(&self) -> &'static str;
    fn waited_at_most(&self, span: &str) -> String;

    // `hwcockpit service`.

    fn which_start_type(&self) -> &'static str;
    fn what_of_service(&self) -> &'static str;
    fn scm_failed(&self, problem: &dyn Display) -> String;
    fn service_stopped(&self) -> String;
    fn service_not_running(&self) -> &'static str;
    fn service_running(&self) -> &'static str;
    fn service_already_running(&self) -> &'static str;
    fn service_not_installed(&self, name: &str) -> String;
    fn service_disabled(&self) -> &'static str;
    fn service_ended(&self, code: u32) -> String;
    /// It ended again at once because another run of the service holds the
    /// hardware (`hwcockpit_ipc::service_exit::ALREADY_RUNNING`, ADR-0248).
    fn service_held_by_another_run(&self) -> &'static str;
    /// Not stopped, or not started, after `seconds`.
    fn service_pending(&self, seconds: u64, stopping: bool, name: &str) -> String;
    /// A start type by Windows' own word for it.
    fn start_type_name(&self, how: StartType) -> &'static str;
    /// The receipt of a changed start type, and what the type means.
    fn start_type_changed(&self, name: &str) -> String;
    fn start_type_means(&self, how: StartType) -> String;
    fn start_type_not_set(&self, what: &str) -> String;

    // `hwcockpit driver install`.

    fn what_of_driver(&self) -> &'static str;
    fn driver_setup_missing(&self, setup: &Path) -> String;
    /// The setup is not the one this build carries: its SHA-256 differs
    /// from the one `pawnio.txt` pins, and it was not started.
    fn driver_setup_altered(&self, setup: &Path) -> String;
    fn driver_installing(&self) -> &'static str;
    fn driver_setup_not_started(&self, problem: &dyn Display) -> String;
    fn driver_installed(&self) -> &'static str;
    fn driver_needs_reboot(&self) -> &'static str;
    fn driver_failed(&self, code: i32) -> String;
    fn driver_no_code(&self) -> &'static str;

    // The switches: `event-log`, `embedded-controller`, `smu-table`,
    // `asus-fans`.

    /// What a switch is set to, and whether that is the default.
    fn switch_line(&self, switch: Switch, on: bool, standard: bool) -> String;
    /// It is set so already.
    fn already(&self, switch: Switch, on: bool) -> String;
    /// A service that says nothing of what the switch is about.
    fn silent_about(&self, switch: Switch) -> &'static str;
    fn event_log_changed(&self, on: bool) -> &'static str;
    fn event_log_where(&self) -> &'static str;
    fn event_log_what(&self) -> &'static str;
    fn event_log_rest(&self) -> &'static str;
    fn event_log_always(&self) -> &'static str;
    fn ec_changed(&self, on: bool) -> &'static str;
    fn ec_risk(&self) -> &'static str;
    fn ec_state(&self, state: &str, reason: Option<&str>) -> String;
    fn af_changed(&self, on: bool) -> &'static str;
    fn af_risk(&self) -> &'static str;
    fn af_state(&self, state: &str, reason: Option<&str>, listed: bool) -> String;
    fn af_listed(&self, model: &str) -> String;
    fn af_read(&self, sensors: &str) -> String;
    fn smu_changed(&self, on: bool) -> &'static str;
    fn smu_risk(&self) -> &'static str;
    fn smu_state(&self, state: &str, reason: Option<&str>) -> String;
    fn smu_version(&self, version: u32) -> String;
    fn smu_memory_clock(&self, found: f32, expected: f32) -> String;

    // `hwcockpit log-level`.

    fn log_level_line(&self, level: LogLevel, standard: bool) -> String;
    /// The line of the log files: where they are, or why there are none.
    fn log_files_line(&self, directory: Option<&str>) -> String;
    fn log_level_overridden(&self) -> &'static str;
    fn log_level_changed(&self, level: LogLevel) -> String;
    fn log_level_already(&self, level: LogLevel) -> String;

    // `hwcockpit floor` (ADR-0263).

    /// No change named, or a change without its value: the closed set.
    fn which_floor_change(&self) -> String;
    /// A value that is no duty from nought to a hundred.
    fn not_a_percent(&self, value: &str) -> String;
    /// An output the service does not have.
    fn unknown_output(&self, control: &str) -> String;
    /// The change made.
    fn floor_changed(&self, control: &str, change: FloorChange) -> String;
    /// The entry holds it already; nothing stored.
    fn floor_already(&self, control: &str, change: FloorChange) -> String;
    /// Somebody stored another configuration between the reading and the
    /// store; nothing stored.
    fn floor_conflict(&self) -> &'static str;
    /// The service's check refused the value, and why.
    fn floor_invalid(&self, why: &str) -> String;

    // `hwcockpit external`.

    fn which_program(&self) -> &'static str;
    fn already_allowed(&self, program: &str) -> String;
    fn allowed_now(&self, program: &str) -> String;
    fn not_waiting(&self, program: &str) -> String;
    fn denied_new(&self, program: &str) -> String;
    fn denied(&self, program: &str) -> String;
    fn neither(&self, program: &str) -> String;
    fn revoked(&self, program: &str) -> String;
    fn no_programs(&self) -> &'static str;
    fn program_waiting(&self, name: &str, id: &str, account: &str, validity: u32) -> String;
    fn allow_or_deny(&self, id: &str) -> String;
    fn program_allowed(&self, name: &str, id: &str, account: &str, validity: u32) -> String;
    fn external_kind(&self, kind: ExternalKind) -> &'static str;

    // `hwcockpit full-speed`.

    fn full_speed_asked(&self) -> &'static str;
    fn full_speed_not_unreadable(&self) -> &'static str;

    // `hwcockpit window`.

    fn what_of_window(&self) -> &'static str;
    fn window_opening(&self) -> &'static str;
    fn window_hidden(&self) -> &'static str;
    fn interface_not_running(&self) -> &'static str;
    fn interface_unreachable(&self, problem: &dyn Display) -> String;
    fn interface_not_elevated(&self) -> &'static str;
    fn interface_missing(&self) -> &'static str;
    fn interface_starting(&self) -> &'static str;
    fn not_started(&self, program: &Path, error: &dyn Display) -> String;
}

/// A label of the status's column with its padding and colon, as every line
/// of `hwcockpit status` starts: "  Dienst           : ".
pub(crate) fn labelled(label: Label) -> String {
    format!("  {:<17}: ", speech().label(label))
}

/// Whether an alarm still waits for somebody to have seen it (ADR-0105).
///
/// The same two states the window reads as such, so that both count the
/// same alarms.
pub(crate) fn unacknowledged(alarm: &Alarm) -> bool {
    alarm.state == "active_unacknowledged" || alarm.state == "cleared_unacknowledged"
}

/// Whether an alarm's condition still holds - every state but the cleared
/// one, a state a newer service adds included, as the window reads it.
pub(crate) fn active(alarm: &Alarm) -> bool {
    alarm.state != "cleared_unacknowledged"
}

/// How urgent a priority is, most urgent first; one this build does not know
/// last.
fn rank(priority: &str) -> u8 {
    match priority {
        "high" => 0,
        "medium" => 1,
        _ => 2,
    }
}

/// The alarms in the order the window's list shows them: what is active
/// before what is over, then what nobody has seen, then the most urgent,
/// then the newest.
pub(crate) fn ordered(alarms: &[Alarm]) -> Vec<&Alarm> {
    let mut sorted: Vec<&Alarm> = alarms.iter().collect();
    sorted.sort_by(|left, right| {
        (!active(left))
            .cmp(&!active(right))
            .then((!unacknowledged(left)).cmp(&!unacknowledged(right)))
            .then(rank(&left.priority).cmp(&rank(&right.priority)))
            .then(right.since.cmp(&left.since))
    });
    sorted
}

/// A number of things, in the singular or the plural, or `none` - in German
/// and in English alike: "1 Kurve", "2 Kurven", "keine Kurve".
pub(crate) fn count(number: usize, one: &str, many: &str, none: &str) -> String {
    match number {
        0 => none.to_owned(),
        1 => format!("1 {one}"),
        _ => format!("{number} {many}"),
    }
}

/// Whether an output is a USB device's (ADR-0182) or a graphics card's
/// (ADR-0188), whose proof run is said of the device and not of a chip and its
/// board. The window's rule for a USB device, read off the front of the
/// identifier as there; a card's cooler, under `gpu/`, is a device's as well.
pub(crate) fn of_a_device(control: &str) -> bool {
    control.starts_with("hid/") || control.starts_with("gpu/")
}

/// Whether an output is the mainboard's - of its chip or of the simulated
/// one -, whose own control is the BIOS: the window's rule (`keeper_of` in
/// `crates/hwcockpit-ui/src/words/shared.rs`), read off the front of the
/// identifier as there. Any other output's own control is its device.
pub(crate) fn of_the_board(control: &str) -> bool {
    control.starts_with("lpc/") || control.starts_with("mock/")
}

/// The chips the outputs belong to, each once, in order: an output's
/// identifier less its last two segments.
pub(crate) fn chips_of(controls: &[String]) -> Vec<&str> {
    let chips: std::collections::BTreeSet<&str> = controls
        .iter()
        .filter_map(|control| control.rsplitn(3, '/').nth(2))
        .collect();
    chips.into_iter().collect()
}

/// Formats a duration in words - "h", "min" and "s" in every language.
pub(crate) fn duration(seconds: u64) -> String {
    let (hours, rest) = (seconds / 3600, seconds % 3600);
    let (minutes, seconds) = (rest / 60, rest % 60);

    if hours > 0 {
        format!("{hours} h {minutes} min")
    } else if minutes > 0 {
        format!("{minutes} min {seconds} s")
    } else {
        format!("{seconds} s")
    }
}

/// A moment in UTC, to the minute and said so, where this machine's clock
/// cannot be asked - the same in every language.
pub(crate) fn utc_moment(ms: u64) -> String {
    let utc = crate::history::utc(ms);
    format!("{} UTC", utc.get(..16).unwrap_or(&utc).replace('T', " "))
}

/// Formats one reading with its unit.
///
/// The decimal separator is a point rather than the German comma, in German
/// as in English: this column is read by people and piped into other tools,
/// and a comma would collide with both splitting on it and sorting
/// numerically.
pub(crate) fn reading(value: Option<f64>, kind: &str) -> String {
    let Some(value) = value else {
        // Not "0": a reading that is not there and one that is zero are
        // different things, and a fan at 0 rpm is a fact worth telling from a
        // sensor that said nothing.
        return "–".to_owned();
    };

    match unit(kind) {
        "rpm" => format!("{value:.0} rpm"),
        "B" => bytes(value),
        // To the millivolt, as the chips report it.
        "V" => format!("{value:.3} V"),
        "s" => span(value),
        // Whole decibels, as Windows reports a signal (ADR-0157).
        "dBm" => format!("{value:.0} dBm"),
        // To the milliampere, as a USB controller reports a fan's (ADR-0182).
        "A" => format!("{value:.3} A"),
        // Whole things, counted: a drive was switched on 842 times.
        "" if kind == "count" => format!("{value:.0}"),
        other => format!("{value:.1} {other}"),
    }
}

/// The value at `index` of a frame, with its unit - marked with a `?` when it
/// is stale, as the service's own log marks it (`ReadingsLine` in
/// `crates/hwcockpitd/src/logging.rs`).
///
/// A stale value is `null` in the frame's `s` and its last value is in `q`
/// (ADR-0117). Shown as `–` it would look like a sensor that is not there;
/// shown bare it would look current.
pub(crate) fn shown(frame: &Frame, index: usize, kind: &str) -> String {
    if let Some(entry) = frame.quality(index)
        && entry.state == ValueState::Stale
        && let Some(last) = entry.last
    {
        return format!("{}?", reading(Some(last), kind));
    }
    reading(frame.s.get(index).copied().flatten(), kind)
}

/// Whether any value of a frame is shown as stale, for the legend under the
/// table.
pub(crate) fn any_stale(frame: &Frame) -> bool {
    frame
        .q
        .iter()
        .any(|entry| entry.state == ValueState::Stale && entry.last.is_some())
}

/// A span of time, in the unit it is read in.
///
/// The service keeps every span in seconds however long it is (ADR-0033),
/// and what a drive counts are its operating hours - thousands of them.
fn span(seconds: f64) -> String {
    const HOUR: f64 = 3600.0;
    if seconds.abs() >= HOUR {
        format!("{:.0} h", seconds / HOUR)
    } else {
        format!("{:.0} min", seconds / 60.0)
    }
}

/// An amount of memory, in the binary units a machine counts it in.
fn bytes(value: f64) -> String {
    const MIB: f64 = 1024.0 * 1024.0;
    const GIB: f64 = MIB * 1024.0;
    if value >= GIB {
        format!("{:.1} GiB", value / GIB)
    } else {
        format!("{:.0} MiB", value / MIB)
    }
}

/// The unit a sensor kind is measured in - the same symbols in every
/// language.
pub(crate) fn unit(kind: &str) -> &'static str {
    match kind {
        "temperature" => "°C",
        "speed" => "rpm",
        "voltage" => "V",
        // A load, and a battery's level (ADR-0186): both per cent.
        "load" | "level" => "%",
        "clock" => "MHz",
        "power" => "W",
        "throughput" => "B/s",
        "data" => "B",
        "duration" => "s",
        "signal" => "dBm",
        // A USB device's (ADR-0182).
        "current" => "A",
        "flow" => "l/h",
        // A battery's (ADR-0186): what it holds.
        "energy" => "Wh",
        // `count` has no unit of its own, and neither has a kind this build
        // does not know - `reading` tells the two apart by the kind itself.
        _ => "",
    }
}

/// The header of the watch table: one column per sensor.
pub(crate) fn header(layout: &Layout) -> String {
    layout
        .sensors
        .iter()
        .map(|sensor| format!("{:>10}", short(&sensor.id)))
        .collect::<Vec<_>>()
        .join(" ")
}

/// One row of the watch table.
pub(crate) fn row(frame: &Frame, layout: &Layout) -> String {
    layout
        .sensors
        .iter()
        .enumerate()
        .map(|(index, sensor)| format!("{:>10}", shown(frame, index, &sensor.kind)))
        .collect::<Vec<_>>()
        .join(" ")
}

/// The last two segments of an identifier, for a narrow column.
fn short(id: &str) -> String {
    let segments: Vec<&str> = id.rsplit('/').take(2).collect();
    segments.into_iter().rev().collect::<Vec<_>>().join("/")
}

#[cfg(test)]
mod tests;
