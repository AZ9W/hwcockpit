// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! What the bridge says, watched for the tray and the notifications as well
//! as kept for the window, beside the [`Feed`] that fills the model.
//!
//! Both work whether or not a window is open: while it is closed, the tray
//! icon is the whole interface (F-053), and the notifications have to reach
//! somebody whose window is closed (ADR-0106). So they are worked out here,
//! on the bridge's thread: the tray's state, its tooltip and its menu are
//! handed to the loop's thread ([`tray::Shows`]) only when they changed, and
//! a notification is sent from here with no lock held.

use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use crate::bridge::{Chosen, Connection, Profiles, Sink};
use crate::model::Feed;
use crate::notify::{self, Announced, Notifier, Occasion, Occasions};
use crate::preferences::Notifications;
use crate::standing::{self, Grounds, Standing};
use crate::tray::{self, Shows};
use crate::words;
use hwcockpit_ipc::{
    CalibrationProgress, ConfigChanged, ConsentRequest, Frame, HistoryResult, IdentifyProgress,
    Layout, ProofProgress, Right, SystemInfo, SystemStatus,
};

/// What the watch keeps of what the bridge said.
#[derive(Debug, Default)]
struct Seen {
    /// The last layout, kept because a frame on its own cannot say which of
    /// its values are temperatures.
    layout: Option<Layout>,
    /// The profiles as last told, for the tooltip and the tray menu.
    profiles: Profiles,
    /// Whether this session may switch them (the right `operate`).
    may_switch: bool,
    /// What the service said about itself on connecting: the warnings the
    /// tray's state reads, and the emergency rule's sources its notification
    /// names. Absent without a connection.
    info: Option<SystemInfo>,
    /// The status as last asked for. Absent without a connection, so that an
    /// emergency from before it broke is not read as one after it came back.
    status: Option<SystemStatus>,
    /// The state the tray icon shows, to change its image only when the
    /// state changes.
    shown: Option<Standing>,
    /// What was last put on the tray as its readings, to put it there only when
    /// it changed: a frame comes up to ten times a second.
    readings: String,
    /// The high alarms already told (ADR-0114). Kept across a broken
    /// connection, so that the same run of the service is not told twice.
    announced: Announced,
}

/// Where the tray's changes go: to the loop that holds the tray, through
/// its proxy (`window.rs`) - a function, so that this side names no event
/// loop (ADR-0226).
pub(crate) type ToTray = Box<dyn Fn(Shows) + Send + Sync>;

/// The bridge's listener for the window, the tray and the notifications.
pub(crate) struct Watch {
    feed: Feed,
    to_tray: ToTray,
    notifier: Arc<dyn Notifier>,
    /// The two switches, read each time an occasion comes
    /// (`notify::stored_switches`).
    switches: fn() -> Notifications,
    /// When the two notifications are due (ADR-0106). Shared with the thread
    /// that counts the seconds without a connection (`window.rs`).
    occasions: Arc<Mutex<Occasions>>,
    seen: Mutex<Seen>,
}

impl Watch {
    /// A watch that feeds the model through `feed`, hands the tray's changes
    /// to `to_tray` and sends its notifications through `notifier`.
    pub(crate) fn new(
        feed: Feed,
        to_tray: ToTray,
        notifier: Arc<dyn Notifier>,
        occasions: Arc<Mutex<Occasions>>,
    ) -> Self {
        Self {
            feed,
            to_tray,
            notifier,
            switches: notify::stored_switches,
            occasions,
            seen: Mutex::new(Seen::default()),
        }
    }

    fn seen(&self) -> std::sync::MutexGuard<'_, Seen> {
        self.seen.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Hands a change to the tray.
    fn show(&self, shows: Shows) {
        (self.to_tray)(shows);
    }

    /// Puts the state on the tray icon, if it is not the one already there.
    fn show_standing(&self, seen: &mut Seen, standing: Standing) {
        if seen.shown != Some(standing) {
            seen.shown = Some(standing);
            self.show(Shows::Standing(standing));
        }
    }

    /// Puts the readings on the tray, if they are not the ones already there.
    fn show_readings(&self, seen: &mut Seen, text: String) {
        if seen.readings != text {
            seen.readings.clone_from(&text);
            self.show(Shows::Readings(text));
        }
    }
}

impl std::fmt::Debug for Watch {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("Watch")
            .field("feed", &self.feed)
            .field("notifier", &self.notifier)
            .field("seen", &self.seen)
            .finish_non_exhaustive()
    }
}

impl Sink for Watch {
    fn connection(&self, connection: &Connection) {
        self.feed.connection(connection);
        let may_switch = connection.connected && connection.rights.contains(&Right::Operate);
        let mut seen = self.seen();
        seen.may_switch = may_switch;
        // The same right opens the tray's way back to the BIOS.
        self.show(Shows::MayOperate(may_switch));
        self.occasions
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .connection(connection.connected, Instant::now());
        if !connection.connected {
            // What the last session said is not true of the next one.
            seen.status = None;
            seen.info = None;
            self.show_standing(&mut seen, Standing::Disconnected);
            // Better than a stale number on the icon: after the service
            // stops, the last reading is no longer a reading of anything.
            let text = tray::tooltip(
                Standing::Disconnected,
                None,
                None,
                None,
                &Chosen::default(),
                &words::current(),
            );
            self.show_readings(&mut seen, text);
        }
    }

    fn info(&self, info: &SystemInfo) {
        self.feed.info(info);
        self.seen().info = Some(info.clone());
    }

    fn status(&self, status: &SystemStatus) {
        self.feed.status(status);
        // Read at the next frame, which is never more than a cycle away: the
        // frame carries the readings the emergency's notification names.
        //
        // The high alarms' notifications, once per number (ADR-0114). Here
        // and not at the next frame: the list comes with the status, and the
        // layout that names the output arrived before it (`bridge.rs`).
        let due: Vec<_> = {
            let mut seen = self.seen();
            seen.status = Some(status.clone());
            let Seen {
                announced, layout, ..
            } = &mut *seen;
            let raised = announced.raised(
                &status.alarms,
                Duration::from_secs(status.uptime_s),
                Instant::now(),
            );
            let host = words::current().host();
            raised
                .iter()
                .filter_map(|alarm| notify::alarm_body(alarm, layout.as_ref(), host))
                .collect()
        };
        // With no lock held: showing one reads the switches from a file.
        for (urgent, body) in due {
            notify::send(
                &*self.notifier,
                (self.switches)(),
                Occasion::Alarm(urgent),
                &body,
            );
        }
    }

    fn layout(&self, layout: &Layout) {
        self.feed.layout(layout);
        self.seen().layout = Some(layout.clone());
    }

    fn frame(&self, frame: &Frame) {
        self.feed.frame(frame);

        // Worked out whether or not a window exists: while the window is
        // closed, the tray icon is the whole interface (F-053).
        let body = {
            let mut seen = self.seen();
            let standing = standing::standing_of(Grounds {
                connected: true,
                status: seen.status.as_ref(),
                layout: seen.layout.as_ref(),
                frame: Some(frame),
                warnings: seen
                    .info
                    .as_ref()
                    .map_or(&[], |info| info.warnings.as_slice()),
            });
            self.show_standing(&mut seen, standing);

            // The emergency's notification, once when the rule takes hold of
            // outputs (ADR-0106). Not where it holds and has nothing to move:
            // that is no emergency (ADR-0139), `emergency_holds` does not say
            // one, and nothing is sent. So whoever is told is told of fans at
            // 100 %, and the title needs no second wording (ADR-0138 had one
            // for a day).
            let took_hold = self
                .occasions
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .emergency(standing::emergency_holds(seen.status.as_ref(), Some(frame)));
            let speech = words::current();
            let body = took_hold.then(|| {
                notify::emergency_body(
                    seen.info.as_ref(),
                    seen.status.as_ref(),
                    seen.layout.as_ref(),
                    Some(frame),
                    &speech,
                )
            });
            let text = tray::tooltip(
                standing,
                seen.layout.as_ref(),
                Some(frame),
                seen.profiles.active_name(),
                &seen.profiles.chosen,
                &speech,
            );
            self.show_readings(&mut seen, text);
            body
        };

        // With no lock held: showing it reads the switches from a file.
        if let Some(body) = body {
            notify::send(
                &*self.notifier,
                (self.switches)(),
                Occasion::Emergency,
                &body,
            );
        }
    }

    fn history(&self, history: &HistoryResult) {
        self.feed.history(history);
    }

    fn config_changed(&self, changed: &ConfigChanged) {
        self.feed.config_changed(changed);
    }

    fn calibration(&self, progress: &CalibrationProgress) {
        self.feed.calibration(progress);
    }

    fn identify(&self, progress: &IdentifyProgress) {
        self.feed.identify(progress);
    }

    fn proof(&self, progress: &ProofProgress) {
        self.feed.proof(progress);
    }

    fn consent_requested(&self, request: &ConsentRequest) {
        self.feed.consent_requested(request);
    }

    fn stored_here(&self, revision: u64) {
        // The window's alone: the tray shows the profile in force whoever
        // put it there.
        self.feed.stored_here(revision);
    }

    fn unread(&self, failure: &crate::bridge::Failure) {
        // The window's alone as well: the curve editor says why it has no
        // configuration to show. Without this the trait's empty default
        // swallowed it, and the editor's panel for a configuration that
        // could not be read never appeared outside the tests.
        self.feed.unread(failure);
    }

    fn profiles(&self, profiles: &Profiles) {
        self.feed.profiles(profiles);
        let mut seen = self.seen();
        self.show(Shows::Profiles(profiles.clone(), seen.may_switch));
        seen.profiles = profiles.clone();
    }
}

/// Counts the seconds without a connection on a thread of its own and sends
/// the lost service's notification when they are due (ADR-0106): the bridge
/// says so on every attempt to connect, and the time between attempts is not
/// what the ten seconds are measured in.
///
/// # Errors
///
/// Where the thread could not be started.
pub(crate) fn count_the_seconds(
    occasions: Arc<Mutex<Occasions>>,
    notifier: Arc<dyn Notifier>,
) -> std::io::Result<()> {
    std::thread::Builder::new()
        .name("hwcockpit-ui-occasions".to_owned())
        .spawn(move || {
            loop {
                std::thread::sleep(notify::TICK);
                let due = occasions
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .tick(Instant::now());
                if due {
                    let body = words::current().host().lost_body;
                    let wanted = notify::stored_switches();
                    notify::send(&*notifier, wanted, Occasion::Lost, body);
                }
            }
        })
        .map(drop)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Model;
    use hwcockpit_ipc::{Alarm, ControlInfo, SensorInfo};

    /// The notifications handed over, by title and sentence.
    #[derive(Debug, Default)]
    struct Kept(Mutex<Vec<(String, String)>>);

    impl Notifier for Kept {
        fn hint(&self, title: &str, body: &str) -> Result<(), String> {
            self.0
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .push((title.to_owned(), body.to_owned()));
            Ok(())
        }
    }

    /// The tray of a test: what it was handed, in order.
    type Handed = Arc<Mutex<Vec<Shows>>>;

    /// A watch whose tray is a list and whose switches are these.
    fn watch(switches: fn() -> Notifications) -> (Watch, Arc<Kept>, Handed) {
        let kept = Arc::new(Kept::default());
        let handed: Handed = Arc::new(Mutex::new(Vec::new()));
        let tray = Arc::clone(&handed);
        let watch = Watch {
            feed: Feed::quiet(Arc::new(Mutex::new(Model::default()))),
            to_tray: Box::new(move |shows| {
                tray.lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .push(shows);
            }),
            notifier: Arc::clone(&kept) as Arc<dyn Notifier>,
            switches,
            occasions: Arc::new(Mutex::new(Occasions::default())),
            seen: Mutex::new(Seen::default()),
        };
        (watch, kept, handed)
    }

    fn both() -> Notifications {
        Notifications {
            emergency: true,
            service_lost: true,
        }
    }

    fn neither() -> Notifications {
        Notifications {
            emergency: false,
            service_lost: false,
        }
    }

    fn taken(handed: &Handed) -> Vec<Shows> {
        std::mem::take(&mut *handed.lock().unwrap_or_else(PoisonError::into_inner))
    }

    fn told(kept: &Kept) -> Vec<(String, String)> {
        kept.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    fn layout() -> Layout {
        Layout {
            layout: 1,
            sensors: vec![SensorInfo {
                wiring: None,
                id: "cpu/0/temp/package".to_owned(),
                kind: "temperature".to_owned(),
                name: "CPU-Paket".to_owned(),
                trust: None,
            }],
            controls: vec![ControlInfo {
                id: "lpc/x/control/0".to_owned(),
                name: "AIO-Pumpe".to_owned(),
                min_duty: 20.0,
                supports_zero: false,
                stopping_needs_release: false,
                no_firmware_automatic: false,
                writable: true,
                trust: None,
                writing: None,
                tachometer: None,
            }],
        }
    }

    fn frame(celsius: f64, duty: f32, why: &str) -> Frame {
        Frame {
            seq: 1,
            t: 0,
            layout: 1,
            s: vec![Some(celsius)],
            c: vec![(Some(duty), why.to_owned())],
            q: vec![],
            h: vec![],
        }
    }

    fn status(emergency: bool, alarms: Vec<Alarm>) -> SystemStatus {
        SystemStatus {
            regulating: true,
            holding: None,
            emergency,
            emergency_state: if emergency { "active" } else { "armed" }.to_owned(),
            emergency_controls: Some(u32::from(emergency)),
            emergency_devices: Vec::new(),
            uptime_s: 60,
            cycles: 60,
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
            alarms,
            process_memory_bytes: None,
        }
    }

    fn pump_alarm() -> Alarm {
        Alarm {
            id: 1,
            code: "pump_stopped".to_owned(),
            priority: "high".to_owned(),
            state: "active_unacknowledged".to_owned(),
            since: 1_000,
            cleared: None,
            source: Some("lpc/x/control/0".to_owned()),
            duty: Some(60.0),
            start: Some(40.0),
            held_s: Some(20.0),
            unreturned: false,
            unreached: false,
        }
    }

    fn connected() -> Connection {
        Connection {
            connected: true,
            rights: vec![Right::Read, Right::Operate],
            ..Connection::default()
        }
    }

    fn info() -> SystemInfo {
        let mut info: SystemInfo = serde_json::from_value(serde_json::json!({
            "service": "0.1.0",
            "protocol": hwcockpit_ipc::PROTOCOL_VERSION,
            "driver": { "usable": true },
            "chips": [],
            "warnings": []
        }))
        .expect("an info");
        info.emergency = Some(hwcockpit_ipc::EmergencyInfo {
            sources: vec!["cpu/0/temp/package".to_owned()],
            enter_celsius: 92.0,
            exit_celsius: 85.0,
            hold_s: 10.0,
            basis: "throttle".to_owned(),
            by_itself: None,
            bounds: None,
        });
        info
    }

    /// The tray learns what the bridge said, and each thing only when it
    /// changed: the right to operate, the state, the readings
    /// - and without a connection, the grey state and a line that says so.
    #[test]
    fn the_tray_is_told_what_changed_and_nothing_twice() {
        let (watch, _, handed) = watch(both);
        watch.connection(&connected());
        watch.layout(&layout());
        watch.frame(&frame(50.0, 40.0, "curve"));
        let first = taken(&handed);
        assert_eq!(first.len(), 3, "{first:?}");
        assert_eq!(first[0], Shows::MayOperate(true));
        assert_eq!(first[1], Shows::Standing(Standing::Normal));
        assert!(
            matches!(&first[2], Shows::Readings(text) if text.contains("CPU-Paket")),
            "{first:?}"
        );

        watch.frame(&frame(50.0, 40.0, "curve"));
        assert_eq!(taken(&handed), [], "the same frame changes nothing");

        watch.connection(&Connection::default());
        let lost = taken(&handed);
        assert_eq!(lost.len(), 3, "{lost:?}");
        assert_eq!(lost[0], Shows::MayOperate(false));
        assert_eq!(lost[1], Shows::Standing(Standing::Disconnected));
        assert!(
            matches!(&lost[2], Shows::Readings(text) if !text.contains("CPU-Paket")),
            "{lost:?}"
        );
    }

    /// The profiles go to the menu with the right to switch them.
    #[test]
    fn the_profiles_go_to_the_menu_with_the_right_to_switch() {
        let (watch, _, handed) = watch(both);
        watch.connection(&connected());
        let profiles = Profiles {
            all: vec![("leise".to_owned(), "Leise".to_owned())],
            active: Some("leise".to_owned()),
            ..Profiles::default()
        };
        watch.profiles(&profiles);
        assert_eq!(
            taken(&handed).last(),
            Some(&Shows::Profiles(profiles, true))
        );
    }

    /// An emergency is told once when it takes hold, with its source and
    /// temperature; a high alarm once by its number, with the output's name
    /// (ADR-0106, ADR-0114) - however often the frames and statuses say so.
    #[test]
    fn an_emergency_and_a_high_alarm_are_each_told_once() {
        let (watch, kept, _) = watch(both);
        watch.connection(&connected());
        watch.info(&info());
        watch.layout(&layout());
        for _ in 0..3 {
            watch.status(&status(true, vec![pump_alarm()]));
            watch.frame(&frame(96.0, 100.0, "emergency"));
        }
        let told = told(&kept);
        assert_eq!(told.len(), 2, "{told:?}");
        assert!(told[0].1.starts_with("AIO-Pumpe: "), "{told:?}");
        assert!(told[1].1.ends_with("CPU-Paket, 96 °C"), "{told:?}");
    }

    /// Decided on 2026-11-21: a card's emergency is told once, and not
    /// again after a gap in the card's reading through which its rule
    /// stands - the status says the emergency through the gap, beside a
    /// count of nought and a frame that holds no output for it -, and the
    /// tray stays at the emergency throughout.
    #[test]
    fn a_gap_in_a_card_s_reading_tells_its_emergency_no_second_time() {
        let (watch, kept, handed) = watch(both);
        watch.connection(&connected());
        watch.info(&info());
        watch.layout(&layout());
        let card = |controls: u32| {
            let mut status = status(true, Vec::new());
            status.emergency_state = "armed".to_owned();
            status.emergency_controls = Some(controls);
            status.emergency_devices = vec!["gpu/nvidia/0/temp/core".to_owned()];
            status
        };
        watch.status(&card(1));
        watch.frame(&frame(50.0, 100.0, "emergency"));
        watch.status(&card(0));
        watch.frame(&frame(50.0, 40.0, "curve"));
        watch.status(&card(1));
        watch.frame(&frame(50.0, 100.0, "emergency"));
        assert_eq!(told(&kept).len(), 1, "{:?}", told(&kept));
        let standings: Vec<Shows> = taken(&handed)
            .into_iter()
            .filter(|shows| matches!(shows, Shows::Standing(_)))
            .collect();
        assert_eq!(standings, [Shows::Standing(Standing::Emergency)]);
    }

    /// A configuration the bridge could not read reaches the window's
    /// model, where the curve editor reads why it has nothing to show.
    #[test]
    fn a_configuration_that_could_not_be_read_reaches_the_model() {
        let model = Arc::new(Mutex::new(Model::default()));
        let (mut watch, _, _) = watch(both);
        watch.feed = Feed::quiet(Arc::clone(&model));
        watch.unread(&crate::bridge::Failure::of(
            crate::bridge::FailureCode::InternalError,
        ));
        let unread = model
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .unread
            .clone();
        assert_eq!(
            unread.map(|failure| failure.code),
            Some(crate::bridge::FailureCode::InternalError)
        );
    }

    /// The emergency's switch off: neither is told, and the tray still
    /// shows the emergency.
    #[test]
    fn a_switch_that_is_off_tells_nothing() {
        let (watch, kept, handed) = watch(neither);
        watch.connection(&connected());
        watch.layout(&layout());
        watch.status(&status(true, vec![pump_alarm()]));
        watch.frame(&frame(96.0, 100.0, "emergency"));
        assert_eq!(told(&kept), []);
        assert!(taken(&handed).contains(&Shows::Standing(Standing::Emergency)));
    }
}
