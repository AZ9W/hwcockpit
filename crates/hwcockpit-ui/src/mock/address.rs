// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The made-up service's switches, read from the program's arguments:
//! `--mock-scenario=offline`, `--mock-start=declined`, `--mock-boot=slow` -
//! one argument per parameter, named after it.
//!
//! A word a parameter does not know is said in the log and the default
//! taken, rather than not starting.

use crate::bridge::FailureCode;

/// The scenarios, each under its word of `--mock-scenario=`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) enum Scenario {
    /// What stands without the parameter.
    #[default]
    Normal,
    /// Like `normal`, then after four seconds the service is gone: the
    /// connection says `unreachable`, frames stop, and "Dienst starten"
    /// brings it back (`offline`).
    Offline,
    /// The emergency rule holds every output at 100 % (`emergency`).
    Emergency,
    /// The processor throttles (`throttling`).
    Throttling,
    /// The emergency rule is not armed (`unarmed`).
    Unarmed,
    /// The data directory could not be made the service's own (ADR-0221):
    /// the run reads only, takes nothing over and stores nothing
    /// (`unsecured`).
    Unsecured,
    /// The saved hardware state could not be read at the start (ADR-0223): the
    /// run writes nothing, its status holds with `state_unreadable`, and
    /// `controls.full` runs every output at full (`unreadable`).
    Unreadable,
    /// Running, with trouble (`limited`): the board's SYSTIN has gone stale,
    /// so the case fan whose curve follows it is `blind`; another program
    /// wrote to the rear case fan; the hard disk answered nothing.
    Limited,
    /// The rear case fan given up on after its writes kept failing, until
    /// somebody takes it back (ADR-0223; `undriveable`, `given_up.rs`).
    Undriveable,
    /// The same, and its hand-back confirmed by nothing: neither with its
    /// board nor at full (decided on 2026-11-18; `unreached`,
    /// `given_up.rs`).
    Unreached,
    /// Another program wrote to the rear case fan and its hand-back to the
    /// BIOS after that was refused, so the other program alone drives it,
    /// until somebody takes it back (ADR-0272; `unreturned`, `unreturned.rs`).
    Unreturned,
    /// The graphics card's own emergency rule holds every regulated output
    /// at 100 %, the processor cool (ADR-0253; `card-emergency`,
    /// `card_emergency.rs`).
    CardEmergency,
    /// The emergency rule's source lost while running, every output with its
    /// board after the grace time, and the source back twenty seconds in
    /// (ADR-0223; `source-lost`, `lost.rs`).
    SourceLost,
}

impl Scenario {
    /// Whether the emergency rule holds: the processor stands at its
    /// threshold.
    pub(crate) fn rule_holds(self) -> bool {
        matches!(self, Self::Emergency | Self::Throttling)
    }

    /// Whether a graphics card's own emergency rule holds (ADR-0253): the
    /// card stands over its rule's entry, and the processor does not.
    pub(crate) fn card_rule_holds(self) -> bool {
        self == Self::CardEmergency
    }
}

/// The battery of the made-up machine (`--mock-battery=`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) enum BatteryWord {
    /// A desktop without one.
    #[default]
    None,
    /// The notebook's battery, on mains and charging (`notebook`).
    Notebook,
    /// The same battery unplugged, the rate negative and a time left
    /// (`discharging`).
    Discharging,
    /// A battery in no unit, discharging: no watt-hours and no rate
    /// (`relative`).
    Relative,
    /// The notebook's battery unplugged and nearly empty, which Windows
    /// says is critical (`critical`).
    Critical,
    /// Two batteries: the notebook's on mains and charging, and a second
    /// on mains and not charging (`two`).
    Two,
}

/// Whether a curve with a warning is stored (`--mock-curve=`,
/// ADR-0146).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) enum CurveWord {
    /// The made-up configuration, in which no curve falls (`plain`).
    #[default]
    Plain,
    /// One curve more, "Abluft · fallend", a graph on the board's sensor
    /// that turns its fan down as it gets warmer, assigned to nothing
    /// (`falling`).
    Falling,
}

/// How the made-up proof run ends (`--mock-proof=`, ADR-0173).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) enum ProofWord {
    /// The speed follows the driven duty and comes back, every byte is
    /// back, and the run passes (`passes`).
    #[default]
    Passes,
    /// The write lands where the fan does not feel it: the run ends with
    /// `did_not_move` at the end of the driven part (`fails`).
    Fails,
}

/// How the made-up machine's wireless interface stands (`--mock-wifi=`,
/// ADR-0157).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) enum WifiWord {
    /// There and associated with nothing, its signal in the layout and
    /// reading nothing (`disconnected`).
    #[default]
    Disconnected,
    /// Associated: a signal round -55 dBm, channel 116, the standard
    /// `wifi6` and a trickle of traffic (`connected`).
    Connected,
    /// The same with location off in Windows: no standard, and
    /// `standard_missing: "location"` in its place (`withheld`).
    Withheld,
}

impl WifiWord {
    /// Whether the interface is associated with anything (`associated`).
    pub(crate) fn associated(self) -> bool {
        self != Self::Disconnected
    }
}

/// The outputs of the made-up machine (`--mock-outputs=`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) enum OutputsWord {
    /// The board's outputs as the machine has them.
    #[default]
    All,
    /// No output at all, the status holding with `no_control` (`none`).
    None,
    /// Outputs none of which is writable, holding with
    /// `no_writable_control` (`readonly`).
    ReadOnly,
}

/// How the made-up board's chip is wired (`--mock-board=`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) enum BoardWord {
    /// As the made-up machine is.
    #[default]
    Plain,
    /// As the test machine's is: inputs with nothing on them
    /// (`implausible`, ADR-0159).
    Implausible,
    /// A board the table has a row for: "+5V" and "+12V" through the
    /// board's divider, and "CPU Fan" and "Chassis Fan #1" on the first two
    /// headers (`table`).
    Table,
}

/// Another machine than the made-up one (`--mock-machine=`): the made-up
/// service's answers changed on their way into the window, in the fields
/// named and nowhere else - `unmatched`, `two-adapters`, `three-adapters`
/// and `boardless`. `another.rs` makes the changes.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) enum MachineWord {
    /// The made-up machine as it is (`own`).
    #[default]
    Own,
    /// The card read for its temperature and its fan alone, as the service
    /// describes one it could not match to its Windows adapter (ADR-0161,
    /// 5.1): `gpu/nvidia/0` unmatched (`unmatched`).
    Unmatched,
    /// Two graphics adapters, the card and the card again under another
    /// prefix (`two-adapters`).
    TwoAdapters,
    /// Three of them (`three-adapters`).
    ThreeAdapters,
    /// No board chip found, a failed sensor's alarm, nothing to move and a
    /// single profile (`boardless`).
    Boardless,
}

/// The USB devices of the made-up machine (`--mock-usb=`, ADR-0182).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) enum UsbWord {
    /// None.
    #[default]
    None,
    /// An NZXT Kraken X, read under `hid/kraken-x/0`, and an NZXT GRID+ V3
    /// the service knows and does not read (`cooler`).
    Cooler,
    /// The same two, the Kraken X of firmware 4.0.2: read, its pump and fans
    /// marked "Andere Firmware" and never written (`firmware`, ADR-0288).
    Firmware,
}

/// When the made-up processor's TCC offset arrives (`--mock-offset=`,
/// ADR-0151).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) enum OffsetWord {
    /// There when the mock starts.
    #[default]
    Early,
    /// A minute into the mock's clock (`late`).
    Late,
}

/// How the made-up Windows' power plan and mode go (`--mock-power=`,
/// ADR-0210).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) enum PowerWord {
    /// Balanced, unchanged.
    #[default]
    Steady,
    /// Switched every minute between best performance and balanced
    /// (`switches`).
    Switches,
}

/// Whether the case curve's source stands still (`--mock-source=`,
/// ADR-0212).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) enum SourceWord {
    /// SYSTIN reads as ever.
    #[default]
    Moving,
    /// SYSTIN has stood still since fourteen minutes before the start
    /// (`still`).
    Still,
}

/// What writing to the made-up board's chip rests on (`--mock-writing=`,
/// ADR-0173).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) enum WritingWord {
    /// The NCT6779D, proven for writing on the test machine (`proven`).
    #[default]
    Proven,
    /// The same chip, its family proven on no machine: its outputs marked,
    /// and those a profile drives that have a speed sensor and no stored
    /// calibration waiting for one (`unproven`).
    Unproven,
    /// The same again behind an EC window: asked about before its first
    /// takeover (`ec`).
    Ec,
}

/// Which processor the made-up machine has (`--mock-cpu=`, ADR-0183).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) enum CpuWord {
    /// The quad-core Intel the machine has had since there was one.
    #[default]
    Intel,
    /// A Ryzen 3 3300X instead: Tctl, one chiplet, per core the voltage it
    /// asks for, its clock and its power (`amd`).
    Amd,
    /// A Core i9-12900K instead: sixteen cores, the eight performance cores
    /// ranked above the eight efficient ones (`i9`).
    I9,
}

/// Whether the made-up processor's telemetry is read (`--mock-telemetry=`,
/// ADR-0184).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) enum TelemetryWord {
    /// No telemetry, nothing said.
    #[default]
    None,
    /// The notebook's Core Ultra 7 155H and its sixteen sensors, with its
    /// NPU (`mtl`); only with the Intel.
    Mtl,
}

/// Which graphics units the made-up machine has, and how its card reports
/// its cooler (`--mock-graphics=`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) enum GraphicsWord {
    /// The card alone, as the machine has been since there was one.
    #[default]
    Card,
    /// The processor's own graphics as well, listed before the card
    /// (`integrated`).
    Integrated,
    /// The card alone, its cooler reported as the test machine's passively
    /// cooled GT 1030 reports its own: no speed sensor (`passive`).
    Passive,
    /// The card alone as the Ryzen machine's GTX 1650: one cooler on the
    /// newer interface, marked and not writable until its proof, and the
    /// driver's throttling point (`gtx1650`).
    Gtx1650,
}

/// Which drive the made-up machine has on its SATA port (`--mock-drive=`;
/// ADR-0162, ADR-0166), or a USB stick in the card reader's place.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) enum DriveWord {
    /// The hard disk, running.
    #[default]
    Plain,
    /// The test machine's Samsung SSD 830, named by its maker's profile
    /// (`samsung`).
    Samsung,
    /// The hard disk asleep since four minutes before the start (`asleep`).
    Asleep,
    /// The hard disk counting eight pending sectors (`pending`).
    Pending,
    /// The hard disk Windows cannot say runs, never read (`protected`).
    Protected,
    /// The hard disk running, and a USB stick in the card reader's place:
    /// a letter, what it is doing, no temperature and no health (`stick`).
    Stick,
}

/// How far the made-up session's rights go (`--mock-rights=`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) enum RightsWord {
    /// What an ordinary window has, `read` and `operate`: the rights of an
    /// administrator account whose window was not started elevated
    /// (`operate`).
    #[default]
    Operate,
    /// `read`, `operate` and `manage`, as in a window run as administrator:
    /// the emergency rule's thresholds and the approved accounts can be
    /// changed (`manage`).
    Manage,
}

impl RightsWord {
    /// The rights of the session, as the connection lists them.
    pub(crate) fn rights(self) -> &'static [&'static str] {
        match self {
            Self::Operate => &["read", "operate"],
            Self::Manage => &["read", "operate", "manage"],
        }
    }
}

/// Whether the made-up board's embedded controller is one the service has a
/// map for (`--mock-ec=`, ADR-0181).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) enum EcWord {
    /// The test machine's ASUS P8Z77-I DELUXE, which the map does not list.
    #[default]
    None,
    /// A ROG CROSSHAIR VIII HERO, listed: the settings page has the switch
    /// (`asus`).
    Asus,
}

/// Whether the made-up machine is an ASUS notebook whose fans the service
/// reads through the firmware (`--mock-notebook=`, ADR-0185).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) enum NotebookWord {
    /// The test machine's board, without the firmware's interface.
    #[default]
    None,
    /// The notebook whose firmware tables were read, listed: its fans read
    /// from the start, without a switch (`asus`).
    Asus,
    /// Another ASUS notebook, not listed: its fans behind the settings
    /// page's switch (`asus-unlisted`).
    AsusUnlisted,
}

/// Whether a made-up program asks to deliver sensors of its own
/// (`--mock-external=`, ADR-0214).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) enum ExternalWord {
    /// No program asks, and the list is empty.
    #[default]
    None,
    /// "Wasser-Brücke" asks four seconds in (`asks`).
    Asks,
}

/// How the made-up detailed report ends (`--mock-detailed=`,
/// ADR-0187).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) enum DetailedWord {
    /// It writes its report.
    #[default]
    Ok,
    /// The prompt was declined.
    Declined,
    /// The service's binary ended with code 1.
    Failed,
    /// It did not end in time.
    Timeout,
    /// The service's binary is not beside the window: refused at once.
    Missing,
    /// The service's binary ended with the code of a `%TEMP%` behind a
    /// junction (`hwcockpit_ipc::report_exit::MISPLACED`, 12): the report
    /// would not have lain where it was asked for.
    Misplaced,
}

/// How the made-up Windows keeps the service (`--mock-service=`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) enum ServiceWord {
    /// The service of the window's own build, installed and running.
    #[default]
    Ok,
    /// Windows knows no service of that name, and the window is connected
    /// all the same: the made-up service runs "in a console" (`missing`).
    Missing,
    /// The same with a service installed and stopped: what answers is not
    /// it (`console`).
    Console,
    /// The start type is "Manuell" (`manual`).
    Manual,
    /// The start type is "Deaktiviert": the service still runs, and once it
    /// is stopped, a start is refused as Windows refuses to start a
    /// disabled service (`disabled`).
    Disabled,
    /// Windows cannot be asked at all: the facts are refused with
    /// `service_unknown` (`unknown`).
    Unknown,
    /// An older build than the window (`older`): from before ADR-0137 it
    /// says nothing of the memory its process holds; from before ADR-0153
    /// it does not know `memory.programs` nor `processor.programs`; from
    /// before ADR-0158 its memory's seventh sensor is the system cache
    /// (`memory/0/data/cache`) and not the standby list; it names no
    /// modules, reads none of their temperatures, and describes the
    /// emergency rule it had before ADR-0142.
    Older,
}

/// Which build the command line beside the window names (`--mock-cli=`,
/// ADR-0128), for the info page's list of builds.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) enum CliWord {
    /// The window's own build, as after an ordinary installation (`ok`).
    #[default]
    Ok,
    /// No build named: the one answer for a command line that is not there
    /// and for one too old to be asked (`missing`).
    Missing,
    /// The window's version with an older commit and its day - those
    /// `--mock-service=older` gives the service (`older`).
    Older,
}

/// What comes of "Dienst beenden" and of the stop in "Dienst neu starten":
/// refused with a code, or the service stopped - and under `stays` the
/// made-up Windows says from the start that its service is stopped while the
/// window stays connected, and a stop takes nothing away.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) enum StopWord {
    #[default]
    Ok,
    Declined,
    Failed,
    Timeout,
    Missing,
    Stays,
}

impl StopWord {
    /// The code each word refuses the command with; none where it resolves.
    pub(crate) fn refusal(self) -> Option<FailureCode> {
        match self {
            Self::Ok | Self::Stays => None,
            Self::Declined => Some(FailureCode::Declined),
            Self::Failed => Some(FailureCode::ElevatedFailed),
            Self::Timeout => Some(FailureCode::Timeout),
            Self::Missing => Some(FailureCode::CliMissing),
        }
    }
}

/// What comes of "Dienst starten".
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) enum StartWord {
    /// It works: a moment later the made-up service is back.
    #[default]
    Ok,
    /// Somebody said no to Windows' prompt.
    Declined,
    /// It did not work, and the window cannot tell why.
    Failed,
    /// The command line was still running when the window stopped waiting.
    Timeout,
    /// The command line is not installed beside the window.
    Missing,
    /// The command line reports the service as started, and the service
    /// never answers the window.
    Silent,
    /// The service ended again at once because another run of it holds the
    /// hardware, and the command line says so by its code (ADR-0248; the
    /// word decided on 2026-11-15).
    Held,
}

impl StartWord {
    /// The code each word refuses the command with; none where it resolves.
    pub(crate) fn refusal(self) -> Option<FailureCode> {
        match self {
            Self::Ok | Self::Silent => None,
            Self::Declined => Some(FailureCode::Declined),
            Self::Failed => Some(FailureCode::ElevatedFailed),
            Self::Timeout => Some(FailureCode::Timeout),
            Self::Missing => Some(FailureCode::CliMissing),
            Self::Held => Some(FailureCode::ServiceHeld),
        }
    }
}

/// How the made-up kernel driver stands (`--mock-driver=`, ADR-0013).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) enum DriverWord {
    /// Installed in the version the service uses.
    #[default]
    Ok,
    /// No driver the service can load: `driver_unavailable`.
    Missing,
    /// Installed and older than the service uses: `driver_outdated`.
    Outdated,
    /// Installed, and its library refused for a signature that does not
    /// hold (ADR-0234): `driver_untrusted`.
    Untrusted,
    /// Installed, and its library refused for a certificate of PawnIO's
    /// publisher the service does not know yet (ADR-0269):
    /// `driver_certificate_new`.
    CertificateNew,
    /// Installed, and its library refused for a file version older than
    /// the service loads (ADR-0269): `driver_library_outdated`.
    LibraryOutdated,
    /// Installed, and its library refused for an interface newer than the
    /// service speaks: `driver_too_new`.
    TooNew,
}

/// What comes of the button that installs the driver (`--mock-install=`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) enum InstallWord {
    /// It works: the setup, then a restart of the service.
    #[default]
    Ok,
    /// Somebody said no to Windows' prompt.
    Declined,
    /// The setup or the restart after it did not work.
    Failed,
    /// Installed, and Windows has to be restarted before it is used.
    Reboot,
    /// The setup beside the command line is not the one HardwareCockpit came with,
    /// and was not started (the word decided on 2026-11-15).
    Altered,
}

impl InstallWord {
    /// The code each word refuses the command with; none where it resolves.
    pub(crate) fn refusal(self) -> Option<FailureCode> {
        match self {
            Self::Ok => None,
            Self::Declined => Some(FailureCode::Declined),
            Self::Failed => Some(FailureCode::ElevatedFailed),
            Self::Reboot => Some(FailureCode::RebootNeeded),
            Self::Altered => Some(FailureCode::SetupAltered),
        }
    }
}

/// What comes of a change only the right to manage may make, carried out by
/// the command line run elevated (`--mock-floor=`, ADR-0263): stored, or
/// refused with a code before anything is stored.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) enum FloorWord {
    /// It works: the one field stored, the revision moved on.
    #[default]
    Ok,
    /// Somebody said no to Windows' prompt.
    Declined,
    /// It did not work, and the window cannot tell why.
    Failed,
    /// Somebody else stored between the command line's reading and its
    /// store.
    Conflict,
}

impl FloorWord {
    /// The code each word refuses the change with; none where it is stored.
    pub(crate) fn refusal(self) -> Option<FailureCode> {
        match self {
            Self::Ok => None,
            Self::Declined => Some(FailureCode::Declined),
            Self::Failed => Some(FailureCode::ElevatedFailed),
            Self::Conflict => Some(FailureCode::Conflict),
        }
    }
}

/// What comes of a new consent or a first proof run, carried out by the
/// command line run elevated (`--mock-first=`, ADR-0262): done, or refused
/// with a code before anything is done.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) enum FirstWord {
    /// It works: the consent given, or the run begun and followed to its
    /// end.
    #[default]
    Ok,
    /// Somebody said no to Windows' prompt.
    Declined,
    /// It did not work, and the window cannot tell why.
    Failed,
}

impl FirstWord {
    /// The code each word refuses the command with; none where it goes
    /// ahead.
    pub(crate) fn refusal(self) -> Option<FailureCode> {
        match self {
            Self::Ok => None,
            Self::Declined => Some(FailureCode::Declined),
            Self::Failed => Some(FailureCode::ElevatedFailed),
        }
    }
}

/// Whether the made-up configuration file could be read (`--mock-config=`,
/// ADR-0062).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) enum ConfigWord {
    #[default]
    Readable,
    /// Sealed: the status names the reason and every change is refused
    /// until a saved copy is put back.
    Sealed,
    /// Sealed as written by a newer version (ADR-0231): format 2 where this
    /// version knows format 1, with the copy kept before the change offered
    /// among the saved copies.
    TooNew,
}

/// Whether the made-up emergency rule reads its source (`--mock-rule=`,
/// ADR-0059).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) enum RuleWord {
    #[default]
    Kept,
    /// Lost: the status says `source_lost` where the rule does not hold.
    Lost,
}

/// Whether another program holds the made-up board's bus (`--mock-bus=`,
/// ADR-0083).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) enum BusWord {
    #[default]
    Free,
    /// Held: the status names the board chip's prefix in `busy`.
    Held,
    /// Held while the board's outputs are taken over, from
    /// [`BUS_STUCK_AFTER_MS`] on and never let go: `busy` from then, and the
    /// alarm `bus_held` once the watchdog's patience has passed (ADR-0220;
    /// `stuck`).
    Stuck,
}

/// How long after the start another program takes the board's bus under
/// `--mock-bus=stuck`, in milliseconds.
pub(crate) const BUS_STUCK_AFTER_MS: u64 = 4_000;

/// How long the bus stays held before it is an alarm, in milliseconds: the
/// watchdog's patience at the made-up service's cycle of a second -
/// `PATIENCE` looks of five, as `patience_for` in
/// `crates/hwcockpitd/src/watchdog.rs` gives for a second.
pub(crate) const BUS_PATIENCE_MS: u64 = 5_000;

/// Whether the made-up service goes on sending frames (`--mock-frames=`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) enum FramesWord {
    #[default]
    Flow,
    /// Stop: no frame of a second `FRAMES_STOP_AFTER_S` or more after the
    /// start, the connection standing.
    Stop,
}

/// What becomes of a notification the made-up service keeps
/// (`--mock-notice=`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) enum NoticeWord {
    #[default]
    Kept,
    /// Pressed two seconds after it was handed over, as somebody pressing
    /// the toast would (ADR-0106).
    Pressed,
}

/// How many seconds after the start the frames stop under
/// `--mock-frames=stop`: the first second's frame comes, the second's does
/// not.
pub(crate) const FRAMES_STOP_AFTER_S: i64 = 2;

/// How the window's start goes.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) enum Boot {
    /// Every piece at once, as when the window opens from the tray.
    #[default]
    Quick,
    /// No session at the window's first question; it stands
    /// [`SESSION_AFTER_MS`] later, and the hour half a second after it.
    Slow,
    /// The same, with an hour that takes five seconds: the start screen
    /// ends at its limit.
    Stuck,
    /// The service cannot be reached until "Dienst starten" brings it.
    Down,
}

/// How long after the window's first question the session stands, in ms.
pub(crate) const SESSION_AFTER_MS: u64 = 300;

impl Boot {
    /// How long the hour takes after the session, for a start that takes
    /// its time.
    pub(crate) fn hour_after_ms(self) -> Option<u64> {
        match self {
            Self::Slow => Some(500),
            Self::Stuck => Some(5000),
            Self::Quick | Self::Down => None,
        }
    }
}

/// How the made-up service keeps its history before the hour
/// (`--mock-history=`, ADR-0056).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) enum Tiers {
    /// The hour of readings and nothing before it, as the setting's default.
    #[default]
    Hour,
    /// Three hours kept, every reading for the last twenty minutes only and
    /// a minute at a time before them, with a gap 45 minutes and a peak 32
    /// minutes before the start (`--mock-history=minutes`).
    Minutes,
    /// A day kept, the hour as readings and the minutes before it
    /// (`--mock-history=day`).
    Day,
}

impl Tiers {
    /// How long every reading is kept, in seconds.
    pub(crate) fn fine(self) -> i64 {
        if self == Self::Minutes {
            THINNED_FINE_S
        } else {
            FINE_S
        }
    }

    /// How many seconds apart the readings a minute is summed from are
    /// (`step_of`).
    pub(crate) fn step(self) -> i64 {
        if self == Self::Day { 60 } else { 5 }
    }

    /// The setting `history_minutes` the configuration stores:
    /// none for the hour, which leaves the made-up configuration's own.
    pub(crate) fn kept_minutes(self) -> Option<u32> {
        match self {
            Self::Hour => None,
            Self::Minutes => Some(THINNED_MINUTES),
            Self::Day => Some(DAY_MINUTES),
        }
    }
}

/// The history the setting keeps under `minutes` and under `day`, in
/// minutes (`THINNED_MINUTES`, `DAY_MINUTES`).
const THINNED_MINUTES: u32 = 180;
const DAY_MINUTES: u32 = 1440;

/// How long every reading is kept under `minutes`, and otherwise, in
/// seconds (`THINNED_FINE_S`, `FINE_S`).
const THINNED_FINE_S: i64 = 20 * 60;
const FINE_S: i64 = 60 * 60;

/// How many minutes before the start the gap and the peak of `minutes`
/// stand (`GAP_BACK_MIN`, `PEAK_BACK_MIN`), how many kelvin the peak rises
/// and for how many seconds (`PEAK_K`, `PEAK_S`).
pub(crate) const GAP_BACK_MIN: i64 = 45;
pub(crate) const PEAK_BACK_MIN: i64 = 32;
pub(crate) const PEAK_K: f64 = 15.0;
pub(crate) const PEAK_S: f64 = 3.0;

/// Every switch read.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct Address {
    pub(crate) scenario: Scenario,
    pub(crate) start: StartWord,
    pub(crate) stop: StopWord,
    pub(crate) boot: Boot,
    pub(crate) history: Tiers,
    pub(crate) battery: BatteryWord,
    pub(crate) outputs: OutputsWord,
    pub(crate) board: BoardWord,
    pub(crate) usb: UsbWord,
    pub(crate) offset: OffsetWord,
    pub(crate) power: PowerWord,
    pub(crate) source: SourceWord,
    pub(crate) cpu: CpuWord,
    pub(crate) telemetry: TelemetryWord,
    pub(crate) graphics: GraphicsWord,
    pub(crate) service: ServiceWord,
    pub(crate) drive: DriveWord,
    pub(crate) wifi: WifiWord,
    pub(crate) curve: CurveWord,
    pub(crate) writing: WritingWord,
    pub(crate) proof: ProofWord,
    pub(crate) rights: RightsWord,
    pub(crate) ec: EcWord,
    pub(crate) notebook: NotebookWord,
    pub(crate) external: ExternalWord,
    pub(crate) detailed: DetailedWord,
    pub(crate) cli: CliWord,
    pub(crate) driver: DriverWord,
    pub(crate) install: InstallWord,
    pub(crate) floor: FloorWord,
    pub(crate) first: FirstWord,
    pub(crate) config: ConfigWord,
    pub(crate) rule: RuleWord,
    pub(crate) bus: BusWord,
    pub(crate) frames: FramesWord,
    pub(crate) notice: NoticeWord,
    pub(crate) machine: MachineWord,
}

impl Address {
    /// No switch at all, as a constant for the pictures' list.
    #[cfg(test)]
    pub(crate) const PLAIN: Self = Self {
        scenario: Scenario::Normal,
        start: StartWord::Ok,
        stop: StopWord::Ok,
        boot: Boot::Quick,
        history: Tiers::Hour,
        battery: BatteryWord::None,
        outputs: OutputsWord::All,
        board: BoardWord::Plain,
        usb: UsbWord::None,
        offset: OffsetWord::Early,
        power: PowerWord::Steady,
        source: SourceWord::Moving,
        cpu: CpuWord::Intel,
        telemetry: TelemetryWord::None,
        graphics: GraphicsWord::Card,
        service: ServiceWord::Ok,
        drive: DriveWord::Plain,
        wifi: WifiWord::Disconnected,
        curve: CurveWord::Plain,
        writing: WritingWord::Proven,
        proof: ProofWord::Passes,
        rights: RightsWord::Operate,
        ec: EcWord::None,
        notebook: NotebookWord::None,
        external: ExternalWord::None,
        detailed: DetailedWord::Ok,
        cli: CliWord::Ok,
        driver: DriverWord::Ok,
        install: InstallWord::Ok,
        floor: FloorWord::Ok,
        first: FirstWord::Ok,
        config: ConfigWord::Readable,
        rule: RuleWord::Kept,
        bus: BusWord::Free,
        frames: FramesWord::Flow,
        notice: NoticeWord::Kept,
        machine: MachineWord::Own,
    };

    /// The switches the arguments name.
    #[expect(
        clippy::too_many_lines,
        reason = "one parameter after the other, each with its words"
    )]
    pub(crate) fn from_arguments(arguments: &[String]) -> Self {
        let word = |name: &str| {
            let prefix = format!("--mock-{name}=");
            arguments
                .iter()
                .rev()
                .find_map(|argument| argument.strip_prefix(&prefix))
                .filter(|word| !word.is_empty())
        };
        Self {
            scenario: chosen("scenario", word("scenario"), |word| match word {
                "normal" => Some(Scenario::Normal),
                "offline" => Some(Scenario::Offline),
                "emergency" => Some(Scenario::Emergency),
                "throttling" => Some(Scenario::Throttling),
                "unarmed" => Some(Scenario::Unarmed),
                "unsecured" => Some(Scenario::Unsecured),
                "unreadable" => Some(Scenario::Unreadable),
                "limited" => Some(Scenario::Limited),
                "undriveable" => Some(Scenario::Undriveable),
                "unreached" => Some(Scenario::Unreached),
                "unreturned" => Some(Scenario::Unreturned),
                "card-emergency" => Some(Scenario::CardEmergency),
                "source-lost" => Some(Scenario::SourceLost),
                _ => None,
            }),
            start: chosen("start", word("start"), |word| match word {
                "ok" => Some(StartWord::Ok),
                "declined" => Some(StartWord::Declined),
                "failed" => Some(StartWord::Failed),
                "timeout" => Some(StartWord::Timeout),
                "missing" => Some(StartWord::Missing),
                "silent" => Some(StartWord::Silent),
                "held" => Some(StartWord::Held),
                _ => None,
            }),
            stop: chosen("stop", word("stop"), |word| match word {
                "ok" => Some(StopWord::Ok),
                "declined" => Some(StopWord::Declined),
                "failed" => Some(StopWord::Failed),
                "timeout" => Some(StopWord::Timeout),
                "missing" => Some(StopWord::Missing),
                "stays" => Some(StopWord::Stays),
                _ => None,
            }),
            boot: chosen("boot", word("boot"), |word| match word {
                "quick" => Some(Boot::Quick),
                "slow" => Some(Boot::Slow),
                "stuck" => Some(Boot::Stuck),
                "down" => Some(Boot::Down),
                _ => None,
            }),
            history: chosen("history", word("history"), |word| match word {
                "hour" => Some(Tiers::Hour),
                "minutes" => Some(Tiers::Minutes),
                "day" => Some(Tiers::Day),
                _ => None,
            }),
            battery: chosen("battery", word("battery"), |word| match word {
                "none" => Some(BatteryWord::None),
                "notebook" => Some(BatteryWord::Notebook),
                "discharging" => Some(BatteryWord::Discharging),
                "relative" => Some(BatteryWord::Relative),
                "critical" => Some(BatteryWord::Critical),
                "two" => Some(BatteryWord::Two),
                _ => None,
            }),
            outputs: chosen("outputs", word("outputs"), |word| match word {
                "none" => Some(OutputsWord::None),
                "readonly" => Some(OutputsWord::ReadOnly),
                _ => None,
            }),
            board: chosen("board", word("board"), |word| match word {
                "plain" => Some(BoardWord::Plain),
                "implausible" => Some(BoardWord::Implausible),
                "table" => Some(BoardWord::Table),
                _ => None,
            }),
            usb: chosen("usb", word("usb"), |word| match word {
                "none" => Some(UsbWord::None),
                "cooler" => Some(UsbWord::Cooler),
                "firmware" => Some(UsbWord::Firmware),
                _ => None,
            }),
            offset: chosen("offset", word("offset"), |word| match word {
                "early" => Some(OffsetWord::Early),
                "late" => Some(OffsetWord::Late),
                _ => None,
            }),
            power: chosen("power", word("power"), |word| match word {
                "steady" => Some(PowerWord::Steady),
                "switches" => Some(PowerWord::Switches),
                _ => None,
            }),
            source: chosen("source", word("source"), |word| match word {
                "moving" => Some(SourceWord::Moving),
                "still" => Some(SourceWord::Still),
                _ => None,
            }),
            cpu: chosen("cpu", word("cpu"), |word| match word {
                "intel" => Some(CpuWord::Intel),
                "amd" => Some(CpuWord::Amd),
                "i9" => Some(CpuWord::I9),
                _ => None,
            }),
            telemetry: chosen("telemetry", word("telemetry"), |word| match word {
                "none" => Some(TelemetryWord::None),
                "mtl" => Some(TelemetryWord::Mtl),
                _ => None,
            }),
            graphics: chosen("graphics", word("graphics"), |word| match word {
                "card" => Some(GraphicsWord::Card),
                "integrated" => Some(GraphicsWord::Integrated),
                "passive" => Some(GraphicsWord::Passive),
                "gtx1650" => Some(GraphicsWord::Gtx1650),
                _ => None,
            }),
            service: chosen("service", word("service"), |word| match word {
                "ok" => Some(ServiceWord::Ok),
                "missing" => Some(ServiceWord::Missing),
                "console" => Some(ServiceWord::Console),
                "older" => Some(ServiceWord::Older),
                "manual" => Some(ServiceWord::Manual),
                "disabled" => Some(ServiceWord::Disabled),
                "unknown" => Some(ServiceWord::Unknown),
                _ => None,
            }),
            drive: chosen("drive", word("drive"), |word| match word {
                "plain" => Some(DriveWord::Plain),
                "samsung" => Some(DriveWord::Samsung),
                "asleep" => Some(DriveWord::Asleep),
                "pending" => Some(DriveWord::Pending),
                "protected" => Some(DriveWord::Protected),
                "stick" => Some(DriveWord::Stick),
                _ => None,
            }),
            wifi: chosen("wifi", word("wifi"), |word| match word {
                "disconnected" => Some(WifiWord::Disconnected),
                "connected" => Some(WifiWord::Connected),
                "withheld" => Some(WifiWord::Withheld),
                _ => None,
            }),
            curve: chosen("curve", word("curve"), |word| match word {
                "plain" => Some(CurveWord::Plain),
                "falling" => Some(CurveWord::Falling),
                _ => None,
            }),
            writing: chosen("writing", word("writing"), |word| match word {
                "proven" => Some(WritingWord::Proven),
                "unproven" => Some(WritingWord::Unproven),
                "ec" => Some(WritingWord::Ec),
                _ => None,
            }),
            proof: chosen("proof", word("proof"), |word| match word {
                "passes" => Some(ProofWord::Passes),
                "fails" => Some(ProofWord::Fails),
                _ => None,
            }),
            rights: chosen("rights", word("rights"), |word| match word {
                "operate" => Some(RightsWord::Operate),
                "manage" => Some(RightsWord::Manage),
                _ => None,
            }),
            ec: chosen("ec", word("ec"), |word| match word {
                "none" => Some(EcWord::None),
                "asus" => Some(EcWord::Asus),
                _ => None,
            }),
            notebook: chosen("notebook", word("notebook"), |word| match word {
                "none" => Some(NotebookWord::None),
                "asus" => Some(NotebookWord::Asus),
                "asus-unlisted" => Some(NotebookWord::AsusUnlisted),
                _ => None,
            }),
            external: chosen("external", word("external"), |word| match word {
                "none" => Some(ExternalWord::None),
                "asks" => Some(ExternalWord::Asks),
                _ => None,
            }),
            detailed: chosen("detailed", word("detailed"), |word| match word {
                "ok" => Some(DetailedWord::Ok),
                "declined" => Some(DetailedWord::Declined),
                "failed" => Some(DetailedWord::Failed),
                "timeout" => Some(DetailedWord::Timeout),
                "missing" => Some(DetailedWord::Missing),
                "misplaced" => Some(DetailedWord::Misplaced),
                _ => None,
            }),
            cli: chosen("cli", word("cli"), |word| match word {
                "ok" => Some(CliWord::Ok),
                "missing" => Some(CliWord::Missing),
                "older" => Some(CliWord::Older),
                _ => None,
            }),
            driver: chosen("driver", word("driver"), |word| match word {
                "ok" => Some(DriverWord::Ok),
                "missing" => Some(DriverWord::Missing),
                "outdated" => Some(DriverWord::Outdated),
                "untrusted" => Some(DriverWord::Untrusted),
                "certificate-new" => Some(DriverWord::CertificateNew),
                "library-outdated" => Some(DriverWord::LibraryOutdated),
                "too-new" => Some(DriverWord::TooNew),
                _ => None,
            }),
            install: chosen("install", word("install"), |word| match word {
                "ok" => Some(InstallWord::Ok),
                "declined" => Some(InstallWord::Declined),
                "failed" => Some(InstallWord::Failed),
                "reboot" => Some(InstallWord::Reboot),
                "altered" => Some(InstallWord::Altered),
                _ => None,
            }),
            floor: chosen("floor", word("floor"), |word| match word {
                "ok" => Some(FloorWord::Ok),
                "declined" => Some(FloorWord::Declined),
                "failed" => Some(FloorWord::Failed),
                "conflict" => Some(FloorWord::Conflict),
                _ => None,
            }),
            first: chosen("first", word("first"), |word| match word {
                "ok" => Some(FirstWord::Ok),
                "declined" => Some(FirstWord::Declined),
                "failed" => Some(FirstWord::Failed),
                _ => None,
            }),
            config: chosen("config", word("config"), |word| match word {
                "readable" => Some(ConfigWord::Readable),
                "sealed" => Some(ConfigWord::Sealed),
                "too_new" => Some(ConfigWord::TooNew),
                _ => None,
            }),
            rule: chosen("rule", word("rule"), |word| match word {
                "kept" => Some(RuleWord::Kept),
                "lost" => Some(RuleWord::Lost),
                _ => None,
            }),
            bus: chosen("bus", word("bus"), |word| match word {
                "free" => Some(BusWord::Free),
                "held" => Some(BusWord::Held),
                "stuck" => Some(BusWord::Stuck),
                _ => None,
            }),
            frames: chosen("frames", word("frames"), |word| match word {
                "flow" => Some(FramesWord::Flow),
                "stop" => Some(FramesWord::Stop),
                _ => None,
            }),
            notice: chosen("notice", word("notice"), |word| match word {
                "kept" => Some(NoticeWord::Kept),
                "pressed" => Some(NoticeWord::Pressed),
                _ => None,
            }),
            machine: chosen("machine", word("machine"), |word| match word {
                "own" => Some(MachineWord::Own),
                "unmatched" => Some(MachineWord::Unmatched),
                "two-adapters" => Some(MachineWord::TwoAdapters),
                "three-adapters" => Some(MachineWord::ThreeAdapters),
                "boardless" => Some(MachineWord::Boardless),
                _ => None,
            }),
        }
    }
}

/// The value a word names, or the default with a word in the log.
fn chosen<T: Default + std::fmt::Debug>(
    name: &str,
    word: Option<&str>,
    read: impl Fn(&str) -> Option<T>,
) -> T {
    let Some(word) = word else {
        return T::default();
    };
    read(word).unwrap_or_else(|| {
        let taken = T::default();
        tracing::warn!(
            parameter = name,
            word,
            taken = ?taken,
            "the made-up service has no such word - taking the default"
        );
        taken
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(arguments: &[&str]) -> Address {
        let arguments: Vec<String> = arguments
            .iter()
            .map(|argument| (*argument).to_owned())
            .collect();
        Address::from_arguments(&arguments)
    }

    #[test]
    #[expect(
        clippy::too_many_lines,
        reason = "one parameter after the other, each with its words"
    )]
    fn the_switches_are_read_by_the_address_s_names_and_words() {
        assert_eq!(read(&["hwcockpit-ui", "--mock"]), Address::default());
        assert_eq!(
            read(&[
                "--mock",
                "--mock-scenario=offline",
                "--mock-start=declined",
                "--mock-boot=stuck",
            ]),
            Address {
                scenario: Scenario::Offline,
                start: StartWord::Declined,
                boot: Boot::Stuck,
                ..Address::default()
            }
        );
        assert_eq!(
            read(&[
                "--mock-scenario=emergency",
                "--mock-battery=notebook",
                "--mock-outputs=readonly",
                "--mock-board=implausible",
                "--mock-usb=cooler",
            ]),
            Address {
                scenario: Scenario::Emergency,
                battery: BatteryWord::Notebook,
                outputs: OutputsWord::ReadOnly,
                board: BoardWord::Implausible,
                usb: UsbWord::Cooler,
                ..Address::default()
            }
        );
        assert_eq!(
            read(&[
                "--mock-offset=late",
                "--mock-power=switches",
                "--mock-source=still",
            ]),
            Address {
                offset: OffsetWord::Late,
                power: PowerWord::Switches,
                source: SourceWord::Still,
                ..Address::default()
            }
        );
        assert_eq!(
            read(&["--mock-cpu=amd", "--mock-telemetry=mtl"]),
            Address {
                cpu: CpuWord::Amd,
                telemetry: TelemetryWord::Mtl,
                ..Address::default()
            }
        );
        assert_eq!(read(&["--mock-cpu=i9"]).cpu, CpuWord::I9);
        assert_eq!(read(&["--mock-cpu=intel"]).cpu, CpuWord::Intel);
        assert_eq!(
            read(&["--mock-telemetry=none"]).telemetry,
            TelemetryWord::None
        );
        // The card alone without the parameter.
        for (word, graphics) in [
            ("card", GraphicsWord::Card),
            ("integrated", GraphicsWord::Integrated),
            ("passive", GraphicsWord::Passive),
            ("gtx1650", GraphicsWord::Gtx1650),
        ] {
            assert_eq!(
                read(&[&format!("--mock-graphics={word}")]).graphics,
                graphics
            );
        }
        // The window's own build without the parameter.
        for (word, service) in [
            ("ok", ServiceWord::Ok),
            ("missing", ServiceWord::Missing),
            ("console", ServiceWord::Console),
            ("older", ServiceWord::Older),
            ("manual", ServiceWord::Manual),
            ("disabled", ServiceWord::Disabled),
            ("unknown", ServiceWord::Unknown),
        ] {
            assert_eq!(read(&[&format!("--mock-service={word}")]).service, service);
        }
        // The window's own build without the parameter, and for a
        // word it does not know.
        for (word, cli) in [
            ("ok", CliWord::Ok),
            ("missing", CliWord::Missing),
            ("older", CliWord::Older),
            ("gone", CliWord::Ok),
        ] {
            assert_eq!(read(&[&format!("--mock-cli={word}")]).cli, cli);
        }
        assert_eq!(read(&[]).cli, CliWord::Ok);
        // `read` and `operate` without the parameter.
        assert_eq!(read(&[]).rights, RightsWord::Operate);
        assert_eq!(read(&["--mock-rights=manage"]).rights, RightsWord::Manage);
        assert_eq!(read(&["--mock-rights=admin"]).rights, RightsWord::Operate);
        assert_eq!(RightsWord::Manage.rights(), ["read", "operate", "manage"]);
        // Nothing listed, nothing asking and a run that writes its report
        // without the parameters; an unknown word takes the default.
        assert_eq!(read(&["--mock-ec=asus"]).ec, EcWord::Asus);
        assert_eq!(read(&["--mock-ec=msi"]).ec, EcWord::None);
        for (word, notebook) in [
            ("none", NotebookWord::None),
            ("asus", NotebookWord::Asus),
            ("asus-unlisted", NotebookWord::AsusUnlisted),
        ] {
            assert_eq!(
                read(&[&format!("--mock-notebook={word}")]).notebook,
                notebook
            );
        }
        assert_eq!(read(&["--mock-external=asks"]).external, ExternalWord::Asks);
        assert_eq!(read(&["--mock-external=many"]).external, ExternalWord::None);
        for (word, detailed) in [
            ("ok", DetailedWord::Ok),
            ("declined", DetailedWord::Declined),
            ("failed", DetailedWord::Failed),
            ("timeout", DetailedWord::Timeout),
            ("missing", DetailedWord::Missing),
            ("misplaced", DetailedWord::Misplaced),
            ("slow", DetailedWord::Ok),
        ] {
            assert_eq!(
                read(&[&format!("--mock-detailed={word}")]).detailed,
                detailed
            );
        }
        // A stop that works without the parameter.
        assert_eq!(read(&["--mock-stop=stays"]).stop, StopWord::Stays);
        assert_eq!(read(&["--mock-stop=declined"]).stop, StopWord::Declined);
        // The hard disk without the parameter.
        for (word, drive) in [
            ("plain", DriveWord::Plain),
            ("samsung", DriveWord::Samsung),
            ("asleep", DriveWord::Asleep),
            ("pending", DriveWord::Pending),
            ("protected", DriveWord::Protected),
            ("stick", DriveWord::Stick),
        ] {
            assert_eq!(read(&[&format!("--mock-drive={word}")]).drive, drive);
        }
        // A desktop without one without the parameter.
        for (word, battery) in [
            ("none", BatteryWord::None),
            ("notebook", BatteryWord::Notebook),
            ("discharging", BatteryWord::Discharging),
            ("relative", BatteryWord::Relative),
            ("critical", BatteryWord::Critical),
            ("two", BatteryWord::Two),
        ] {
            assert_eq!(read(&[&format!("--mock-battery={word}")]).battery, battery);
        }
        // The wireless interface associated with nothing without
        // the parameter.
        for (word, wifi) in [
            ("disconnected", WifiWord::Disconnected),
            ("connected", WifiWord::Connected),
            ("withheld", WifiWord::Withheld),
        ] {
            assert_eq!(read(&[&format!("--mock-wifi={word}")]).wifi, wifi);
        }
        assert!(WifiWord::Withheld.associated() && !WifiWord::Disconnected.associated());
        // The proven chip without the parameter.
        for (word, writing) in [
            ("proven", WritingWord::Proven),
            ("unproven", WritingWord::Unproven),
            ("ec", WritingWord::Ec),
        ] {
            assert_eq!(read(&[&format!("--mock-writing={word}")]).writing, writing);
        }
        // A run that passes without the parameter.
        assert_eq!(read(&[]).proof, ProofWord::Passes);
        assert_eq!(read(&["--mock-proof=fails"]).proof, ProofWord::Fails);
        assert_eq!(read(&["--mock-history=minutes"]).history, Tiers::Minutes);
        assert_eq!(read(&["--mock-history=day"]).history, Tiers::Day);
        // The last word counts, as a parameter written twice in an address.
        assert_eq!(
            read(&["--mock-boot=slow", "--mock-boot=down"]).boot,
            Boot::Down
        );
    }

    #[test]
    fn a_word_it_does_not_know_takes_the_default() {
        let address = read(&[
            "--mock-scenario=stormy",
            "--mock-start=refused",
            "--mock-boot=fast",
            "--mock-history=week",
            "--mock-start=",
            // The Intel and no telemetry for a word they do not know, the
            // case counting.
            "--mock-cpu=ryzen",
            "--mock-cpu=AMD",
            "--mock-telemetry=lnl",
            "--mock-graphics=both",
            // `ok` for a word it does not know.
            "--mock-service=gone",
            "--mock-stop=never",
            // The hard disk for a word it does not know.
            "--mock-drive=ssd",
            "--mock-drive=Samsung",
            // The defaults for a word they do not know.
            "--mock-wifi=on",
            "--mock-battery=full",
        ]);
        assert_eq!(address, Address::default());
    }

    #[test]
    fn each_start_refuses_with_its_code() {
        assert_eq!(StartWord::Ok.refusal(), None);
        assert_eq!(StartWord::Silent.refusal(), None);
        assert_eq!(StartWord::Declined.refusal(), Some(FailureCode::Declined));
        assert_eq!(
            StartWord::Failed.refusal(),
            Some(FailureCode::ElevatedFailed)
        );
        assert_eq!(StartWord::Timeout.refusal(), Some(FailureCode::Timeout));
        assert_eq!(StartWord::Missing.refusal(), Some(FailureCode::CliMissing));
        assert_eq!(StartWord::Held.refusal(), Some(FailureCode::ServiceHeld));
        assert_eq!(read(&["--mock-start=held"]).start, StartWord::Held);
        assert_eq!(Boot::Slow.hour_after_ms(), Some(500));
        assert_eq!(Boot::Stuck.hour_after_ms(), Some(5000));
        assert_eq!(Boot::Quick.hour_after_ms(), None);
    }

    /// A stop refuses with the codes an elevated run has: `ok` and `stays`
    /// resolve, the others refuse with the code each names; and
    /// `--mock-start=` does not reach the stop.
    #[test]
    fn each_stop_refuses_with_its_code() {
        assert_eq!(StopWord::Ok.refusal(), None);
        assert_eq!(StopWord::Stays.refusal(), None);
        assert_eq!(StopWord::Declined.refusal(), Some(FailureCode::Declined));
        assert_eq!(
            StopWord::Failed.refusal(),
            Some(FailureCode::ElevatedFailed)
        );
        assert_eq!(StopWord::Timeout.refusal(), Some(FailureCode::Timeout));
        assert_eq!(StopWord::Missing.refusal(), Some(FailureCode::CliMissing));
        assert_eq!(read(&["--mock-start=declined"]).stop, StopWord::Ok);
        assert_eq!(
            read(&["--mock-start=failed", "--mock-stop=declined"]).stop,
            StopWord::Declined
        );
    }

    /// "is the falling one where it says so": beside another parameter as
    /// well.
    #[test]
    fn the_falling_curve_is_read_where_the_address_says_so() {
        assert_eq!(read(&[]).curve, CurveWord::Plain);
        assert_eq!(read(&["--mock-curve=falling"]).curve, CurveWord::Falling);
        assert_eq!(
            read(&["--mock-rights=manage", "--mock-curve=falling"]).curve,
            CurveWord::Falling
        );
        assert_eq!(read(&["--mock-curve=warned"]).curve, CurveWord::Plain);
    }

    /// The words of the driver, of the button that installs it and of the
    /// configuration.
    #[test]
    fn the_driver_the_installation_and_the_file_are_read_by_their_words() {
        assert_eq!(read(&["--mock"]).driver, DriverWord::Ok);
        assert_eq!(read(&["--mock-driver=missing"]).driver, DriverWord::Missing);
        assert_eq!(
            read(&["--mock-driver=outdated"]).driver,
            DriverWord::Outdated
        );
        assert_eq!(
            read(&["--mock-driver=untrusted"]).driver,
            DriverWord::Untrusted
        );
        assert_eq!(
            read(&["--mock-driver=certificate-new"]).driver,
            DriverWord::CertificateNew
        );
        assert_eq!(
            read(&["--mock-driver=library-outdated"]).driver,
            DriverWord::LibraryOutdated
        );
        assert_eq!(read(&["--mock-driver=too-new"]).driver, DriverWord::TooNew);
        assert_eq!(read(&["--mock-driver=old"]).driver, DriverWord::Ok);
        assert_eq!(
            read(&["--mock-install=reboot"]).install,
            InstallWord::Reboot
        );
        assert_eq!(
            read(&["--mock-install=altered"]).install,
            InstallWord::Altered
        );
        assert_eq!(read(&["--mock-install=later"]).install, InstallWord::Ok);
        // ADR-0263: what comes of a change carried out elevated.
        assert_eq!(read(&["--mock-floor=declined"]).floor, FloorWord::Declined);
        assert_eq!(read(&["--mock-floor=failed"]).floor, FloorWord::Failed);
        assert_eq!(read(&["--mock-floor=conflict"]).floor, FloorWord::Conflict);
        assert_eq!(read(&["--mock-floor=later"]).floor, FloorWord::Ok);
        assert_eq!(FloorWord::Ok.refusal(), None);
        assert_eq!(FloorWord::Declined.refusal(), Some(FailureCode::Declined));
        // ADR-0262: what comes of a new consent or a first proof run
        // carried out elevated.
        assert_eq!(read(&["--mock-first=declined"]).first, FirstWord::Declined);
        assert_eq!(read(&["--mock-first=failed"]).first, FirstWord::Failed);
        assert_eq!(read(&["--mock-first=later"]).first, FirstWord::Ok);
        assert_eq!(read(&["--mock"]).first, FirstWord::Ok);
        assert_eq!(FirstWord::Ok.refusal(), None);
        assert_eq!(FirstWord::Declined.refusal(), Some(FailureCode::Declined));
        assert_eq!(
            FirstWord::Failed.refusal(),
            Some(FailureCode::ElevatedFailed)
        );
        // Not what `--mock-start=` or `--mock-stop=` say.
        let other = read(&["--mock-start=declined", "--mock-stop=failed"]);
        assert_eq!(other.install, InstallWord::Ok);
        assert_eq!(read(&["--mock-config=sealed"]).config, ConfigWord::Sealed);
        assert_eq!(read(&["--mock-config=too_new"]).config, ConfigWord::TooNew);
        assert_eq!(read(&["--mock-config=broken"]).config, ConfigWord::Readable);
        // The rule's source, the bus and the frames.
        assert_eq!(read(&["--mock"]).rule, RuleWord::Kept);
        assert_eq!(read(&["--mock-rule=lost"]).rule, RuleWord::Lost);
        assert_eq!(read(&["--mock-rule=gone"]).rule, RuleWord::Kept);
        assert_eq!(read(&["--mock-bus=held"]).bus, BusWord::Held);
        assert_eq!(read(&["--mock-bus=stuck"]).bus, BusWord::Stuck);
        assert_eq!(read(&["--mock-bus=taken"]).bus, BusWord::Free);
        assert_eq!(
            read(&["--mock-scenario=unsecured"]).scenario,
            Scenario::Unsecured
        );
        assert_eq!(
            read(&["--mock-scenario=unreadable"]).scenario,
            Scenario::Unreadable
        );
        assert_eq!(
            read(&["--mock-scenario=undriveable"]).scenario,
            Scenario::Undriveable
        );
        assert_eq!(
            read(&["--mock-scenario=source-lost"]).scenario,
            Scenario::SourceLost
        );
        assert_eq!(read(&["--mock-frames=stop"]).frames, FramesWord::Stop);
        assert_eq!(read(&["--mock-frames=late"]).frames, FramesWord::Flow);
        // The notifications, pressed or kept.
        assert_eq!(read(&["--mock"]).notice, NoticeWord::Kept);
        assert_eq!(read(&["--mock-notice=pressed"]).notice, NoticeWord::Pressed);
        assert_eq!(read(&["--mock-notice=read"]).notice, NoticeWord::Kept);
        assert_eq!(InstallWord::Ok.refusal(), None);
        assert_eq!(InstallWord::Declined.refusal(), Some(FailureCode::Declined));
        assert_eq!(
            InstallWord::Failed.refusal(),
            Some(FailureCode::ElevatedFailed)
        );
        assert_eq!(
            InstallWord::Reboot.refusal(),
            Some(FailureCode::RebootNeeded)
        );
        assert_eq!(
            InstallWord::Altered.refusal(),
            Some(FailureCode::SetupAltered)
        );
    }

    /// The scenarios of one trouble each added on 2026-11-21: an output
    /// given up on that nothing reached, one left with another program, and
    /// the card's own emergency rule - which is not the processor's.
    #[test]
    fn the_scenarios_of_an_unreached_an_unreturned_output_and_a_card_s_rule_are_read() {
        for (word, scenario) in [
            ("unreached", Scenario::Unreached),
            ("unreturned", Scenario::Unreturned),
            ("card-emergency", Scenario::CardEmergency),
        ] {
            assert_eq!(
                read(&[&format!("--mock-scenario={word}")]).scenario,
                scenario
            );
        }
        assert!(Scenario::CardEmergency.card_rule_holds());
        assert!(!Scenario::CardEmergency.rule_holds());
        assert!(!Scenario::Emergency.card_rule_holds());
    }

    /// The words read beside `--mock-scenario=limited`: the scenario, the
    /// board's words and the other machines, each read by itself.
    #[test]
    fn the_limited_scenario_the_table_s_board_and_the_other_machines_are_read() {
        assert_eq!(
            read(&["--mock-scenario=limited"]),
            Address {
                scenario: Scenario::Limited,
                ..Address::default()
            }
        );
        // Beside the scenario each parameter keeps its own word, and its
        // default without one.
        let limited = read(&["--mock-scenario=limited"]);
        assert_eq!(
            (limited.boot, limited.cli, limited.cpu, limited.drive),
            (Boot::Quick, CliWord::Ok, CpuWord::Intel, DriveWord::Plain)
        );
        assert_eq!(
            (limited.driver, limited.graphics, limited.proof),
            (DriverWord::Ok, GraphicsWord::Card, ProofWord::Passes)
        );
        let switched = read(&[
            "--mock-scenario=limited",
            "--mock-boot=stuck",
            "--mock-cli=older",
            "--mock-service=older",
            "--mock-cpu=amd",
            "--mock-graphics=integrated",
            "--mock-drive=asleep",
            "--mock-wifi=connected",
            "--mock-driver=outdated",
            "--mock-writing=unproven",
            "--mock-proof=fails",
        ]);
        assert_eq!(switched.scenario, Scenario::Limited);
        assert_eq!(
            (switched.boot, switched.cli, switched.cpu, switched.drive),
            (Boot::Stuck, CliWord::Older, CpuWord::Amd, DriveWord::Asleep)
        );
        assert_eq!(
            (switched.driver, switched.graphics, switched.proof),
            (
                DriverWord::Outdated,
                GraphicsWord::Integrated,
                ProofWord::Fails
            )
        );
        assert!(!Scenario::Limited.rule_holds());
        // `plain` without the parameter and for a word it does not know.
        for (word, board) in [
            ("plain", BoardWord::Plain),
            ("implausible", BoardWord::Implausible),
            ("table", BoardWord::Table),
            ("tabled", BoardWord::Plain),
        ] {
            assert_eq!(read(&[&format!("--mock-board={word}")]).board, board);
        }
        assert_eq!(read(&[]).board, BoardWord::Plain);
        // The other machines.
        for (word, machine) in [
            ("own", MachineWord::Own),
            ("unmatched", MachineWord::Unmatched),
            ("two-adapters", MachineWord::TwoAdapters),
            ("three-adapters", MachineWord::ThreeAdapters),
            ("boardless", MachineWord::Boardless),
            ("four-adapters", MachineWord::Own),
        ] {
            assert_eq!(read(&[&format!("--mock-machine={word}")]).machine, machine);
        }
        assert_eq!(read(&[]).machine, MachineWord::Own);
    }

    /// What each history keeps.
    #[test]
    fn each_history_keeps_what_its_setting_keeps() {
        assert_eq!(Tiers::Hour.fine(), 3600);
        assert_eq!(Tiers::Minutes.fine(), 1200);
        assert_eq!(Tiers::Day.fine(), 3600);
        assert_eq!(Tiers::Minutes.step(), 5);
        assert_eq!(Tiers::Day.step(), 60);
        assert_eq!(Tiers::Hour.kept_minutes(), None);
        assert_eq!(Tiers::Minutes.kept_minutes(), Some(180));
        assert_eq!(Tiers::Day.kept_minutes(), Some(1440));
    }
}
