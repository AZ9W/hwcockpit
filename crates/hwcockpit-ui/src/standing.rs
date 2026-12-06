// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! How the machine stands, as the tray icon says it (ADR-0106).
//!
//! The tray's half of the window's light (`shell/light.rs`). The tray icon is
//! the whole interface while the window is closed, which is the normal state
//! of this program (ADR-0218), so it has to answer "is everything all right?"
//! at a glance - and in the same terms the light in the window's header uses,
//! or the two would contradict each other the moment the window opens.
//!
//! # The same rows, as far as the tray knows the same facts
//!
//! The first row that matches wins, in the order of `light_of`:
//!
//! 1. **No connection** - nothing below is known.
//! 2. **Emergency** - the status says there is one, or any output of the frame
//!    is held for the reason `emergency` (`ipc.md`, section 5). Both, because
//!    they arrive at different paces: the frame every cycle, the status every
//!    three seconds (`STATUS_EVERY` in `bridge.rs`). They say the same thing:
//!    an emergency is the rule holding at least one output at 100 % or back
//!    with its own automatic (ADR-0139, ADR-0175), the service counts exactly
//!    those outputs of the frame's row to decide it (`moved_by_the_rule` in
//!    `crates/hwcockpitd/src/control.rs`), and the status is that decision. A
//!    rule that holds with nothing to move - a machine without an output to
//!    regulate, none with a curve, all handed to the BIOS - is no emergency:
//!    neither says one, the icon carries no mark for it and no notification is
//!    sent. Until 2026-10-12 the status said "emergency" there as well, and
//!    this row matched some seventy times a day on a notebook that regulates
//!    nothing.
//! 3. **A high alarm nobody has acknowledged** (ADR-0105, ADR-0114) - active or
//!    over, in the emergency's image and named in the tooltip ("Pumpe steht
//!    still", "Pumpe stand still"). This row is what replaced the window's
//!    latch of ADR-0034, here as in the light: an emergency of seconds stays
//!    red on the tray until somebody acknowledges it.
//! 4. **Everything handed to the BIOS** - `holding: "released"` (ADR-0037).
//! 5. **A high alarm somebody acknowledged, whose condition still holds** -
//!    in the warning's image, still named: a pump that stands is not over
//!    because somebody has seen it.
//! 6. **Limited** - a writable output that is `blind` or `foreign`, an
//!    emergency rule whose source is lost, a source whose bus another program
//!    holds, or a warning of `system.info`.
//! 7. **Normal** - everything else, including a machine with nothing to write
//!    to and the moment before the first frame.
//!
//! Where several high alarms match a row, the one named is one whose
//! condition holds before one that is over, then the newest.
//!
//! Two rows of the light are left out, and on purpose:
//!
//! - **The medium alarms** (a fan of another role stopped, a sensor failed,
//!   a foreign writer): the light counts them with the high ones - in amber
//!   where no high one waits, as the highest open priority (ADR-0105) -, the
//!   tray names only the high ones (ADR-0114). What they are about still
//!   shows here as far as row 6 sees it - a blind or foreign output. Neither
//!   is red for a medium alarm.
//! - **"Messwerte veraltet"** needs the configuration's cycle to know when a
//!   frame is late, which the tray does not read.

use hwcockpit_ipc::{Alarm, Frame, Layout, SystemStatus};

use crate::words::{AlarmWords, Host};

/// A high-priority alarm, as far as the tray tells them apart (ADR-0114).
///
/// Read from the alarm's code; the priority decides whether it is one of
/// these at all ([`Urgent::of`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Urgent {
    /// `emergency`: the rule holds outputs at 100 %, or did (ADR-0139).
    Emergency,
    /// `pump_stopped`.
    PumpStopped,
    /// `fan_stopped` at high priority, which only the role CPU has
    /// (`crates/hwcockpitd/src/alarms.rs`, `stall`).
    CpuFanStopped,
    /// `emergency_source_lost`.
    SourceLost,
    /// `bus_held`: another program holds the bus of a source with outputs taken
    /// over, which stay at their last duty (ADR-0220).
    BusHeld,
    /// `control_undriveable`: an output whose writes kept failing, given up on
    /// (ADR-0223).
    Undriveable,
    /// `control_undriveable` carrying `unreached`: given up on, and neither
    /// its hand-back nor full speed has reached it (decided on 2026-11-18).
    /// The same title; what to do claims no hand-back.
    Unreached,
    /// `state_unreadable`: the saved hardware state could not be read, so the
    /// service writes nothing in this run (ADR-0223).
    StateUnreadable,
    /// A high alarm with a code this build does not know (ADR-0086).
    Unknown,
}

impl Urgent {
    /// The kind of a high alarm; none for any other priority.
    ///
    /// A string compared, not parsed: a priority or a code a later service
    /// adds arrives as something this build passes over or names in general
    /// terms, not as a status it cannot read.
    pub(crate) fn of(alarm: &Alarm) -> Option<Self> {
        if alarm.priority != "high" {
            return None;
        }
        Some(match alarm.code.as_str() {
            "emergency" => Self::Emergency,
            "pump_stopped" => Self::PumpStopped,
            "fan_stopped" => Self::CpuFanStopped,
            "emergency_source_lost" => Self::SourceLost,
            "bus_held" => Self::BusHeld,
            "control_undriveable" if alarm.unreached => Self::Unreached,
            "control_undriveable" => Self::Undriveable,
            "state_unreadable" => Self::StateUnreadable,
            _ => Self::Unknown,
        })
    }

    /// The words of this alarm; none for the emergency, which has its own
    /// word in the table and its own notification (ADR-0106).
    pub(crate) const fn words(self, host: &Host) -> Option<&AlarmWords> {
        match self {
            Self::Emergency => None,
            Self::PumpStopped => Some(&host.pump_stopped),
            Self::CpuFanStopped => Some(&host.cpu_fan_stopped),
            Self::SourceLost => Some(&host.source_lost),
            Self::BusHeld => Some(&host.bus_held),
            Self::Undriveable => Some(&host.undriveable),
            Self::Unreached => Some(&host.unreached),
            Self::StateUnreadable => Some(&host.state_unreadable),
            Self::Unknown => Some(&host.urgent),
        }
    }

    /// The tray's word for it, while its condition holds or once it is over.
    pub(crate) const fn word(self, host: &Host, cleared: bool) -> &'static str {
        match (self.words(host), cleared) {
            (Some(words), false) => words.now,
            (Some(words), true) => words.past,
            (None, false) => host.emergency,
            (None, true) => host.emergency_past,
        }
    }
}

/// Whether an alarm's condition still holds (`ipc.md`, `system.status`).
fn active(alarm: &Alarm) -> bool {
    alarm.state.starts_with("active_")
}

/// How the machine stands, from the tray's point of view.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Standing {
    /// Nothing amiss that the tray can see.
    Normal,
    /// Something is amiss and the fans are still regulated where they can be.
    Limited,
    /// Every output is with its board, by decision (ADR-0037).
    Released,
    /// A high alarm somebody has acknowledged, whose condition still holds
    /// (ADR-0114): seen, and not over.
    Acknowledged(Urgent),
    /// A high alarm nobody has acknowledged, active or - with `cleared` -
    /// over (ADR-0114).
    Alarm {
        /// Which one; the newest of them where there are several.
        urgent: Urgent,
        /// Whether its condition is over.
        cleared: bool,
    },
    /// An emergency: the rule holds every regulated fan at 100 % (ADR-0020),
    /// and there is at least one (ADR-0139).
    Emergency,
    /// No connection to the service: whether anything is regulated is not
    /// known.
    Disconnected,
}

/// Which of the four images the tray shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Badge {
    /// The window icon as it is.
    None,
    /// An amber triangle in the corner.
    Warning,
    /// A red disc with an exclamation mark.
    Emergency,
    /// A grey dial and a grey disc with a bar.
    Disconnected,
}

impl Standing {
    /// The image for this state.
    ///
    /// "BIOS steuert alle Ausgänge" shares the warning's image, as it shares the
    /// light's amber: nothing holds a fan while it stands.
    pub(crate) const fn badge(self) -> Badge {
        match self {
            Self::Normal => Badge::None,
            Self::Limited | Self::Released | Self::Acknowledged(_) => Badge::Warning,
            Self::Alarm { .. } | Self::Emergency => Badge::Emergency,
            Self::Disconnected => Badge::Disconnected,
        }
    }

    /// The words the tooltip leads with, in the language's table - the
    /// light's own words (`STATE_EMERGENCY`, `STATE_RELEASED`,
    /// `STATE_LIMITED`).
    ///
    /// An alarm is named rather than counted, as ADR-0114 asks ("Pumpe steht
    /// still"): the light counts because its list is one click away, and the
    /// tray has no list.
    ///
    /// None for the normal state: the readings are the line then, and a word
    /// that says "all is well" every time is a word nobody reads. None for a
    /// lost connection as well, because the tooltip has said so in a line of
    /// its own since before there were states (`tray.rs`, `tooltip`).
    pub(crate) const fn word(self, host: &Host) -> Option<&'static str> {
        match self {
            Self::Normal | Self::Disconnected => None,
            Self::Limited => Some(host.limited),
            Self::Released => Some(host.released),
            Self::Emergency => Some(host.emergency),
            Self::Acknowledged(urgent) => Some(urgent.word(host, false)),
            Self::Alarm { urgent, cleared } => Some(urgent.word(host, cleared)),
        }
    }
}

/// Everything the state is read from.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Grounds<'a> {
    /// Whether the bridge has a session.
    pub(crate) connected: bool,
    /// The service's status as last asked for; absent until it has answered.
    pub(crate) status: Option<&'a SystemStatus>,
    /// The layout the frame belongs to.
    pub(crate) layout: Option<&'a Layout>,
    /// The current frame.
    pub(crate) frame: Option<&'a Frame>,
    /// What the service says is missing (`system.info`, `warnings`).
    pub(crate) warnings: &'a [String],
}

/// Whether there is an emergency - the rule holds at least one output at 100 %
/// or back with its own automatic (ADR-0139, ADR-0175) -, by either of the two
/// that can say so.
///
/// - **The status** says it as the service decided it (`emergency`; a
///   service from before 2026-10-12 is read as this build means it before
///   the status arrives here, `bridge.rs`) - also through a gap in a
///   device's reading in which its rule stands, while no output of the
///   frame carries the reason (decided on 2026-11-21; `Board::status` in
///   `crates/hwcockpitd/src/ipc/board.rs`).
/// - **A frame with an output held for the reason `emergency`** says it by
///   itself, and up to three seconds before the status: the regulator gives
///   that reason only to an output the plan assigns, while the rule holds
///   (`Regulator::tick` in `crates/hwcockpit-engine/src/regulation.rs`), and
///   those outputs of the frame's row are what the service counts
///   (`moved_by_the_rule` in `crates/hwcockpitd/src/control.rs`). Whatever
///   their duty, as the service counts them since 2026-10-19: an NVIDIA
///   card's cooler the rule handed back to the card has none, and the rule
///   moved it all the same. Until then a duty was asked for as well.
///
/// A rule that holds and moves nothing is in neither: the status says
/// `emergency: false` beside `emergency_state: "active"`, and no output of
/// the frame carries the reason.
///
/// Until 2026-10-12 a second function beside this one,
/// `emergency_regulates`, said whether HardwareCockpit regulates any output while
/// the rule holds, and the notification was worded by it (ADR-0138). It
/// went with ADR-0139: whoever sees an emergency now sees one that holds
/// outputs.
pub(crate) fn emergency_holds(status: Option<&SystemStatus>, frame: Option<&Frame>) -> bool {
    status.is_some_and(|status| status.emergency)
        || frame.is_some_and(|frame| frame.c.iter().any(|(_, why)| why == "emergency"))
}

/// Why a frame says a writable output is with its board against its profile:
/// the window's light and the tray read the same list. Another program's
/// output whose hand-back failed is not with its board but with that
/// program (`foreign_unreturned`, ADR-0272) - no more held by its profile
/// than one that went back.
pub(crate) const UNHELD: [&str; 4] = ["blind", "implausible", "foreign", "foreign_unreturned"];

/// Whether the status alone says the regulation is limited: the emergency
/// rule without its source, or a bus another program holds - two of the
/// rows of "eingeschränkt" both lights share ([`standing_of`] here,
/// `light_of` in `shell/light.rs`).
pub(crate) fn limited_by(status: &SystemStatus) -> bool {
    status.emergency_state == "source_lost" || !status.busy.is_empty()
}

/// Whether any writable output is with its board against its profile -
/// `blind`, `implausible` or `foreign` - or with another program
/// (`foreign_unreturned`; [`UNHELD`]).
///
/// Positional, as the window reads it: the frame's outputs are the layout's,
/// in its order. A frame of another layout is not read at all - its positions
/// name other outputs, and the bridge asks for the new layout at once.
fn unheld(layout: Option<&Layout>, frame: Option<&Frame>) -> bool {
    let (Some(layout), Some(frame)) = (layout, frame) else {
        return false;
    };
    if frame.layout != layout.layout {
        return false;
    }
    layout
        .controls
        .iter()
        .zip(&frame.c)
        .any(|(control, (_, why))| control.writable && UNHELD.contains(&why.as_str()))
}

/// The high alarm the tray names, of those `wanted` picks: one whose condition
/// holds before one that is over, then the newest.
fn named(alarms: &[Alarm], wanted: impl Fn(&Alarm) -> bool) -> Option<(Urgent, &Alarm)> {
    alarms
        .iter()
        .filter(|alarm| wanted(alarm))
        .filter_map(|alarm| Urgent::of(alarm).map(|urgent| (urgent, alarm)))
        .max_by_key(|(_, alarm)| (active(alarm), alarm.since))
}

/// The state, from the first row that matches (see the module's head).
pub(crate) fn standing_of(grounds: Grounds<'_>) -> Standing {
    let Grounds {
        connected,
        status,
        layout,
        frame,
        warnings,
    } = grounds;

    if !connected {
        return Standing::Disconnected;
    }
    if emergency_holds(status, frame) {
        return Standing::Emergency;
    }
    let alarms = status.map_or(&[][..], |status| status.alarms.as_slice());
    if let Some((urgent, alarm)) = named(alarms, |alarm| alarm.state.ends_with("_unacknowledged")) {
        return Standing::Alarm {
            urgent,
            cleared: !active(alarm),
        };
    }
    if status.is_some_and(|status| status.holding.as_deref() == Some("released")) {
        return Standing::Released;
    }
    if let Some((urgent, _)) = named(alarms, |alarm| alarm.state == "active_acknowledged") {
        return Standing::Acknowledged(urgent);
    }
    if unheld(layout, frame) || status.is_some_and(limited_by) || !warnings.is_empty() {
        return Standing::Limited;
    }
    Standing::Normal
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::words::Speech;
    use hwcockpit_ipc::ControlInfo;

    /// The tray's words (`words::Host`) in German, which every test below reads.
    fn german() -> &'static Host {
        Speech::default().host()
    }

    fn control(id: &str, writable: bool) -> ControlInfo {
        ControlInfo {
            id: id.to_owned(),
            name: id.to_owned(),
            min_duty: 20.0,
            supports_zero: true,
            stopping_needs_release: false,
            no_firmware_automatic: false,
            writable,
            trust: None,
            writing: None,
            tachometer: None,
        }
    }

    fn layout() -> Layout {
        Layout {
            layout: 4,
            sensors: vec![],
            controls: vec![control("a", true), control("b", false)],
        }
    }

    fn frame(reasons: &[&str]) -> Frame {
        Frame {
            seq: 1,
            t: 0,
            layout: 4,
            s: vec![],
            c: reasons
                .iter()
                .map(|why| (Some(50.0), (*why).to_owned()))
                .collect(),
            q: vec![],
            h: vec![],
        }
    }

    fn status() -> SystemStatus {
        SystemStatus {
            regulating: true,
            holding: None,
            emergency: false,
            emergency_state: "armed".to_owned(),
            emergency_controls: Some(0),
            emergency_devices: Vec::new(),
            uptime_s: 10,
            cycles: 10,
            active_profile: None,
            config_sealed: None,
            config_too_new: None,
            busy: vec![],
            unchecked: Vec::new(),
            uncheckable: Vec::new(),
            awaiting_consent: Vec::new(),
            unproven: Vec::new(),
            frozen: Vec::new(),
            undriveable: Vec::new(),
            all_full: false,
            alarms: vec![],
            process_memory_bytes: None,
        }
    }

    fn of(
        connected: bool,
        status: Option<&SystemStatus>,
        frame: Option<&Frame>,
        warnings: &[String],
    ) -> Standing {
        let layout = layout();
        standing_of(Grounds {
            connected,
            status,
            layout: Some(&layout),
            frame,
            warnings,
        })
    }

    #[test]
    fn without_a_connection_nothing_else_is_read() {
        // An emergency from before the connection broke is not one now: the
        // light in the window says "Keine Verbindung" in this case too.
        let mut holding = status();
        holding.emergency = true;
        assert_eq!(
            of(false, Some(&holding), Some(&frame(&["emergency"])), &[]),
            Standing::Disconnected
        );
    }

    #[test]
    fn an_emergency_is_seen_in_the_frame_before_the_status_says_it() {
        // The frame arrives every cycle, the status every three seconds.
        assert_eq!(
            of(
                true,
                Some(&status()),
                Some(&frame(&["emergency", "hardware"])),
                &[]
            ),
            Standing::Emergency
        );
    }

    /// The status of a machine on which the rule holds and has nothing to
    /// move, as a service of this build says it (ADR-0139): the rule's state
    /// is `active`, and there is no emergency.
    fn holding_nothing(why: &str) -> SystemStatus {
        SystemStatus {
            regulating: false,
            holding: Some(why.to_owned()),
            emergency_state: "active".to_owned(),
            ..status()
        }
    }

    /// ADR-0139: the rule holds and moves nothing - no profile regulates an
    /// output, so every output says `hardware`. The icon carries no mark for
    /// it, the tooltip leads with no word, and no notification is due.
    /// Until 2026-10-12 this was `Standing::Emergency`, read off a status
    /// that said "emergency" for it.
    #[test]
    fn a_rule_that_holds_with_nothing_to_move_puts_no_mark_on_the_icon() {
        let quiet = holding_nothing("nothing_assigned");
        let with_the_bios = frame(&["hardware", "hardware"]);
        assert!(!emergency_holds(Some(&quiet), Some(&with_the_bios)));
        let standing = of(true, Some(&quiet), Some(&with_the_bios), &[]);
        assert_eq!(standing, Standing::Normal);
        assert_eq!(standing.badge(), Badge::None);
        assert_eq!(standing.word(german()), None);

        // A machine without an output to regulate at all, and no frame yet.
        assert!(!emergency_holds(Some(&holding_nothing("no_control")), None));
        assert_eq!(
            of(true, Some(&holding_nothing("no_control")), None, &[]),
            Standing::Normal
        );
    }

    /// Everything handed to the BIOS while the rule holds: the state is the
    /// decision's own, amber, as with a cool processor - not the
    /// emergency's.
    #[test]
    fn a_rule_that_holds_while_everything_is_released_shows_the_release() {
        let standing = of(
            true,
            Some(&holding_nothing("released")),
            Some(&frame(&["hardware", "hardware"])),
            &[],
        );
        assert_eq!(standing, Standing::Released);
        assert_eq!(standing.badge(), Badge::Warning);
    }

    /// The moment an output is regulated again while the rule holds, the frame
    /// shows it held at 100 %, and that is an emergency before the status has
    /// caught up (ADR-0139).
    #[test]
    fn an_output_regulated_again_while_the_rule_holds_is_an_emergency() {
        let stale = holding_nothing("nothing_assigned");
        let held = frame(&["emergency", "hardware"]);
        assert!(emergency_holds(Some(&stale), Some(&held)));
        assert_eq!(
            of(true, Some(&stale), Some(&held), &[]),
            Standing::Emergency
        );
    }

    /// Neither a status nor an output the rule holds: nothing says there is
    /// an emergency.
    #[test]
    fn without_a_status_and_without_a_held_output_there_is_no_emergency() {
        assert!(!emergency_holds(None, Some(&frame(&["hardware", "curve"]))));
        assert!(!emergency_holds(None, None));
    }

    /// ADR-0175: a card's cooler the rule handed back to the card's own
    /// automatic carries the reason and no duty - `(null, "emergency")` - and
    /// is an output the rule moved, as the service counts it
    /// (`moved_by_the_rule`). Until 2026-10-19 a duty was asked for, and such a
    /// frame said no emergency.
    #[test]
    fn a_card_handed_back_by_the_rule_is_an_emergency_in_the_frame() {
        let mut handed_back = frame(&["hardware", "emergency"]);
        handed_back.c[1].0 = None;
        assert!(emergency_holds(
            Some(&holding_nothing("nothing_assigned")),
            Some(&handed_back)
        ));
        assert!(emergency_holds(None, Some(&handed_back)));
    }

    #[test]
    fn an_emergency_outranks_everything_that_is_amiss() {
        let mut holding = status();
        holding.emergency = true;
        holding.holding = Some("released".to_owned());
        holding.busy = vec!["lpc/nct6798d".to_owned()];
        assert_eq!(
            of(
                true,
                Some(&holding),
                None,
                &["no_mainboard_chip".to_owned()]
            ),
            Standing::Emergency
        );
    }

    #[test]
    fn handing_everything_to_the_bios_is_its_own_state() {
        let mut released = status();
        released.holding = Some("released".to_owned());
        let standing = of(
            true,
            Some(&released),
            Some(&frame(&["blind", "hardware"])),
            &[],
        );
        assert_eq!(standing, Standing::Released);
        assert_eq!(standing.badge(), Badge::Warning, "amber, as the light is");
    }

    #[test]
    fn a_blind_or_foreign_writable_output_limits() {
        assert_eq!(
            of(
                true,
                Some(&status()),
                Some(&frame(&["blind", "curve"])),
                &[]
            ),
            Standing::Limited
        );
        assert_eq!(
            of(
                true,
                Some(&status()),
                Some(&frame(&["foreign", "curve"])),
                &[]
            ),
            Standing::Limited
        );
    }

    #[test]
    fn an_output_this_build_may_not_write_limits_nothing() {
        // The second output is read only; its board has it whatever happens.
        assert_eq!(
            of(
                true,
                Some(&status()),
                Some(&frame(&["curve", "blind"])),
                &[]
            ),
            Standing::Normal
        );
    }

    #[test]
    fn a_frame_of_another_layout_is_not_read_for_its_positions() {
        let mut other = frame(&["blind", "curve"]);
        other.layout = 5;
        assert_eq!(
            of(true, Some(&status()), Some(&other), &[]),
            Standing::Normal
        );
    }

    #[test]
    fn a_lost_source_a_held_bus_or_a_warning_limits() {
        let mut lost = status();
        lost.emergency_state = "source_lost".to_owned();
        assert_eq!(of(true, Some(&lost), None, &[]), Standing::Limited);

        let mut busy = status();
        busy.busy = vec!["lpc/nct6798d".to_owned()];
        assert_eq!(of(true, Some(&busy), None, &[]), Standing::Limited);

        assert_eq!(
            of(
                true,
                Some(&status()),
                None,
                &["driver_unavailable".to_owned()]
            ),
            Standing::Limited
        );
    }

    #[test]
    fn a_machine_in_order_is_normal_and_says_no_word() {
        let standing = of(
            true,
            Some(&status()),
            Some(&frame(&["curve", "hardware"])),
            &[],
        );
        assert_eq!(standing, Standing::Normal);
        assert_eq!(standing.badge(), Badge::None);
        assert_eq!(standing.word(german()), None);
    }

    #[test]
    fn before_the_status_and_the_first_frame_it_is_normal() {
        // The moment after the connection comes up. The icon does not jump to
        // a warning nobody can name.
        assert_eq!(of(true, None, None, &[]), Standing::Normal);
    }

    fn alarm(id: u64, code: &str, priority: &str, state: &str, since: u64) -> Alarm {
        Alarm {
            id,
            code: code.to_owned(),
            priority: priority.to_owned(),
            state: state.to_owned(),
            since,
            cleared: state.starts_with("cleared_").then_some(since + 1_000),
            source: Some("lpc/nct6798d/control/1".to_owned()),
            duty: Some(60.0),
            start: Some(40.0),
            held_s: Some(20.0),
            unreturned: false,
            unreached: false,
        }
    }

    fn with_alarms(alarms: Vec<Alarm>) -> SystemStatus {
        SystemStatus { alarms, ..status() }
    }

    #[test]
    fn an_unacknowledged_high_alarm_is_red_and_named() {
        let pump = with_alarms(vec![alarm(
            1,
            "pump_stopped",
            "high",
            "active_unacknowledged",
            1_000,
        )]);
        let standing = of(true, Some(&pump), Some(&frame(&["curve", "hardware"])), &[]);
        assert_eq!(
            standing,
            Standing::Alarm {
                urgent: Urgent::PumpStopped,
                cleared: false
            }
        );
        assert_eq!(standing.badge(), Badge::Emergency);
        assert_eq!(standing.word(german()), Some("Pumpe steht still"));
    }

    /// Over, and nobody has seen it: still red, and said in the past, because
    /// "steht still" would no longer be true (ADR-0114, "active or cleared").
    #[test]
    fn a_cleared_unacknowledged_high_alarm_stays_red_in_the_past() {
        let fan = with_alarms(vec![alarm(
            2,
            "fan_stopped",
            "high",
            "cleared_unacknowledged",
            1_000,
        )]);
        let standing = of(true, Some(&fan), None, &[]);
        assert_eq!(standing.badge(), Badge::Emergency);
        assert_eq!(standing.word(german()), Some("CPU-Lüfter stand still"));
    }

    /// The window's latch of ADR-0034, as the service now keeps it: an
    /// emergency of seconds stays on the tray until it is acknowledged.
    #[test]
    fn an_emergency_that_is_over_stays_red_until_acknowledged() {
        let over = with_alarms(vec![alarm(
            3,
            "emergency",
            "high",
            "cleared_unacknowledged",
            1_000,
        )]);
        let standing = of(true, Some(&over), Some(&frame(&["curve", "curve"])), &[]);
        assert_eq!(standing.badge(), Badge::Emergency);
        assert_eq!(standing.word(german()), Some("Es gab einen Notfall"));
    }

    #[test]
    fn an_acknowledged_active_high_alarm_is_amber_and_still_named() {
        let seen = with_alarms(vec![alarm(
            4,
            "emergency_source_lost",
            "high",
            "active_acknowledged",
            1_000,
        )]);
        let mut lost = seen.clone();
        lost.emergency_state = "source_lost".to_owned();
        for status in [&seen, &lost] {
            let standing = of(true, Some(status), None, &[]);
            assert_eq!(standing, Standing::Acknowledged(Urgent::SourceLost));
            assert_eq!(standing.badge(), Badge::Warning);
            assert_eq!(standing.word(german()), Some("Notfallregel ohne Messwert"));
        }
    }

    /// ADR-0114: disconnected first, then the emergency or an unacknowledged
    /// high alarm, then the rest.
    #[test]
    fn the_alarm_rows_keep_the_order_of_adr_0114() {
        let waiting = alarm(5, "pump_stopped", "high", "active_unacknowledged", 1_000);
        let seen = alarm(6, "pump_stopped", "high", "active_acknowledged", 1_000);

        let mut holding = with_alarms(vec![waiting.clone()]);
        holding.emergency = true;
        assert_eq!(of(false, Some(&holding), None, &[]), Standing::Disconnected);
        assert_eq!(of(true, Some(&holding), None, &[]), Standing::Emergency);

        let mut released = with_alarms(vec![waiting]);
        released.holding = Some("released".to_owned());
        assert!(matches!(
            of(true, Some(&released), None, &[]),
            Standing::Alarm { .. }
        ));

        released.alarms = vec![seen.clone()];
        assert_eq!(of(true, Some(&released), None, &[]), Standing::Released);

        let mut busy = with_alarms(vec![seen]);
        busy.busy = vec!["lpc/nct6798d".to_owned()];
        assert_eq!(
            of(
                true,
                Some(&busy),
                Some(&frame(&["blind", "curve"])),
                &["driver_unavailable".to_owned()]
            ),
            Standing::Acknowledged(Urgent::PumpStopped)
        );
    }

    #[test]
    fn a_medium_alarm_does_not_reach_the_tray() {
        let medium = with_alarms(vec![
            alarm(7, "fan_stopped", "medium", "active_unacknowledged", 1_000),
            alarm(8, "sensor_failed", "medium", "active_acknowledged", 2_000),
        ]);
        assert_eq!(
            of(true, Some(&medium), Some(&frame(&["curve", "curve"])), &[]),
            Standing::Normal
        );
    }

    #[test]
    fn a_high_alarm_of_a_later_service_is_named_in_general_terms() {
        let later = with_alarms(vec![alarm(
            9,
            "coolant_low",
            "high",
            "active_unacknowledged",
            1_000,
        )]);
        assert_eq!(
            of(true, Some(&later), None, &[]).word(german()),
            Some("Dringender Alarm")
        );
    }

    /// ADR-0220: a held bus is a high alarm of its own words, not one of a
    /// later service.
    #[test]
    fn a_held_bus_is_named_by_its_own_words() {
        let held = with_alarms(vec![alarm(
            13,
            "bus_held",
            "high",
            "active_unacknowledged",
            1_000,
        )]);
        let standing = of(true, Some(&held), None, &[]);
        assert_eq!(
            standing,
            Standing::Alarm {
                urgent: Urgent::BusHeld,
                cleared: false
            }
        );
        assert_eq!(standing.word(german()), Some("Hardwarezugang blockiert"));
        let over = with_alarms(vec![alarm(
            13,
            "bus_held",
            "high",
            "cleared_unacknowledged",
            1_000,
        )]);
        assert_eq!(
            of(true, Some(&over), None, &[]).word(german()),
            Some("Hardwarezugang war blockiert")
        );
    }

    #[test]
    fn of_several_the_active_and_then_the_newest_is_named() {
        let several = with_alarms(vec![
            alarm(10, "pump_stopped", "high", "cleared_unacknowledged", 9_000),
            alarm(11, "fan_stopped", "high", "active_unacknowledged", 2_000),
            alarm(
                12,
                "emergency_source_lost",
                "high",
                "active_unacknowledged",
                3_000,
            ),
        ]);
        assert_eq!(
            of(true, Some(&several), None, &[]),
            Standing::Alarm {
                urgent: Urgent::SourceLost,
                cleared: false
            }
        );
    }

    #[test]
    fn every_state_but_the_normal_one_has_an_image_of_its_own_kind() {
        assert_eq!(Standing::Limited.badge(), Badge::Warning);
        assert_eq!(Standing::Emergency.badge(), Badge::Emergency);
        assert_eq!(Standing::Disconnected.badge(), Badge::Disconnected);
        assert_eq!(Standing::Emergency.word(german()), Some("Notfall"));
        assert_eq!(Standing::Limited.word(german()), Some("Eingeschränkt"));
        assert_eq!(
            Standing::Released.word(german()),
            Some("BIOS steuert alle Ausgänge")
        );
    }
}
