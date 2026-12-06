// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! What the bridge has said, kept for the window, and the [`Sink`] that
//! keeps it.
//!
//! The window keeps them here and is woken to draw them; what each one is
//! is said in `bridge.rs`.

use std::sync::{Arc, Mutex, PoisonError};

use hwcockpit_ipc::{
    CalibrationProgress, ConfigChanged, ConsentRequest, Frame, HistoryResult, IdentifyProgress,
    Layout, ProofProgress, SensorInfo, SystemInfo, SystemStatus, ValueQuality,
};
use hwcockpit_ui_core::wake::Wake;

use crate::bridge::{Connection, Profiles, Sink};
use crate::charts::history::{DEFAULT_CYCLE_MS, GAP_CYCLES, Record};
use crate::extremes::Extremes;

/// The clock the window reads its moments by, in milliseconds since the
/// epoch: the wall clock, or the made-up service's, which `--mock-at` opens
/// at another instant - for the window and its made-up service alike.
#[derive(Clone)]
pub(crate) struct Clock(Arc<dyn Fn() -> u64 + Send + Sync>);

impl Clock {
    /// A clock that reads this.
    pub(crate) fn of(read: impl Fn() -> u64 + Send + Sync + 'static) -> Self {
        Self(Arc::new(read))
    }

    /// What it reads now.
    pub(crate) fn now_ms(&self) -> u64 {
        (self.0)()
    }
}

impl Default for Clock {
    fn default() -> Self {
        Self::of(|| {
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |since| {
                    u64::try_from(since.as_millis()).unwrap_or(u64::MAX)
                })
        })
    }
}

impl std::fmt::Debug for Clock {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(formatter, "Clock({})", self.now_ms())
    }
}

/// What the window draws from.
#[derive(Debug, Default)]
pub(crate) struct Model {
    /// The clock the moments below are read by.
    pub(crate) clock: Clock,
    /// Whether there is a session.
    pub(crate) connected: bool,
    /// The connection as the bridge last told it; none before it has said
    /// anything, which is a window whose bridge has not tried yet.
    pub(crate) connection: Option<Connection>,
    /// When the window learned that the connection is gone, by [`Clock`];
    /// none while there is one. Set once per outage, so that the connection
    /// panel's "since" is the moment it broke and not that of the latest try.
    pub(crate) lost_at: Option<u64>,
    /// When the last frame was taken, by the service's clock.
    pub(crate) last_frame_at: Option<u64>,
    /// Where the readings on screen end since the connection broke: the last
    /// frame's moment; none while it stands.
    pub(crate) silent_since: Option<u64>,
    /// When the last frame came, by [`Clock`], or the connection came up if
    /// none has come since; none without a connection: what frames that stop
    /// are counted from. The window's clock and not the frame's stamp -
    /// what matters is whether frames still come, which is a question about
    /// arrival.
    pub(crate) heard_at: Option<u64>,
    /// Whether the hour on record has come for this session.
    pub(crate) hour_heard: bool,
    /// Whether the stored configuration has been read in this session - the
    /// bridge reads it for the profiles as it connects (`fetch_profiles` in
    /// `bridge.rs`).
    pub(crate) configured: bool,
    /// What the service said about itself on connecting.
    pub(crate) info: Option<SystemInfo>,
    /// The status as last asked for.
    pub(crate) status: Option<SystemStatus>,
    /// When it came, by [`Clock`]: the service's page counts since when
    /// the service runs from it (read when the status changed).
    pub(crate) status_at: Option<u64>,
    /// The sensors in layout order, each named as the window says it.
    pub(crate) sensors: Vec<SensorInfo>,
    /// The layout as a whole, as the service sent it.
    pub(crate) layout: Option<Layout>,
    /// The latest reading of every sensor, in layout order.
    pub(crate) now: Vec<Option<f64>>,
    /// What the latest frame said of every output, in layout order: the duty
    /// and why. None before a frame of the current layout has come.
    pub(crate) controls: Option<Vec<(Option<f32>, String)>>,
    /// What the latest frame said of the readings that are not valid, by
    /// their place in the layout (`Frame.q`, ADR-0117): stale with the last
    /// value, or missing.
    pub(crate) qualities: std::collections::BTreeMap<usize, ValueQuality>,
    /// The temperature each output's curve holds, in °C, by the output's
    /// place in the layout (`Frame.h`, ADR-0120;
    /// `curves::derivations::held_of`): what the curve editor draws its band
    /// of the hysteresis around.
    pub(crate) held: std::collections::BTreeMap<usize, f64>,
    /// The hour on record and the minutes before it (F-052, ADR-0056), as
    /// the charts draw it.
    pub(crate) record: Record,
    /// The lowest and the highest reading of the hour, for every sensor
    /// (ADR-0194): from the same hour and frames.
    pub(crate) extremes: Extremes,
    /// The profiles as last told.
    pub(crate) profiles: Option<Profiles>,
    /// Why the stored configuration could not be read, while it could not
    /// (`Sink::unread`): what the curve editor says in place of its page.
    pub(crate) unread: Option<crate::bridge::Failure>,
    /// How many times somebody else saved the configuration.
    pub(crate) config_changes: u64,
    /// The revisions this window stored, the newest last and the last
    /// [`STORED_HERE_KEPT`] of them, as the bridge told them
    /// (`Sink::stored_here`): what the curve editor tells this window's
    /// stores from somebody else's by (ADR-0243).
    pub(crate) stored_here: Vec<u64>,
    /// The last word of a running calibration, identification and proof.
    pub(crate) calibration: Option<CalibrationProgress>,
    pub(crate) identify: Option<IdentifyProgress>,
    pub(crate) proof: Option<ProofProgress>,
    /// A program asking to deliver sensors of its own (ADR-0214), and how
    /// many times one asked: the list of programs is read again after each.
    pub(crate) consent: Option<ConsentRequest>,
    pub(crate) consents_heard: u64,
    /// Frames received.
    pub(crate) frames: u64,
}

impl Model {
    /// Names the sensors of the layout held in `words`' language
    /// (`wiring::named`): where the layout comes in, and again after a
    /// change of language (`app.rs`).
    pub(crate) fn name_sensors(&mut self, words: &dyn crate::words::Words) {
        if let Some(layout) = &self.layout {
            self.sensors = crate::wiring::named(&layout.sensors, words);
        }
    }

    fn take_frame(&mut self, frame: &Frame) {
        self.frames += 1;
        // The moment the service took it, taken as the moment it came: the
        // two lie a pipe apart.
        self.last_frame_at = Some(frame.t);
        // Frames come: what is counted from starts again, and a silence
        // said is over.
        if self.connected {
            self.heard_at = Some(self.clock.now_ms());
        }
        let current = self.layout.as_ref().map(|layout| layout.layout);
        if Some(frame.layout) != current {
            return;
        }
        self.now.clone_from(&frame.s);
        self.controls = Some(frame.c.clone());
        self.qualities = frame
            .q
            .iter()
            .map(|quality| (quality.index, quality.clone()))
            .collect();
        self.held = crate::curves::derivations::held_of(Some(frame));
        self.record.record(frame);
        self.extremes.record(frame);
    }

    /// Takes in the state of the connection, and with it the moments the
    /// connection panel is told by.
    fn take_connection(&mut self, connection: &Connection) {
        let was = self.connected;
        self.connected = connection.connected;
        self.connection = Some(connection.clone());
        if connection.connected {
            self.lost_at = None;
            if !was {
                self.silent_since = None;
                // Up again, or for the first time: frames are counted from
                // here, so a service that answers and sends nothing is
                // noticed as well.
                self.heard_at = Some(self.clock.now_ms());
            }
            return;
        }
        // No frames to count while there is nobody to send one.
        self.heard_at = None;
        if self.lost_at.is_none() {
            self.lost_at = Some(self.clock.now_ms());
        }
        // The readings end where the last frame came, and the record is
        // broken off there (`interrupt`), so that no line runs across the
        // outage.
        self.silent_since = self.last_frame_at;
        #[expect(clippy::cast_precision_loss, reason = "milliseconds since 1970")]
        let now = self.clock.now_ms() as f64 / 1000.0;
        self.record.interrupt(now);
        // A reading from before the connection broke is not a current
        // reading, and a status from back then says nothing about now. The
        // layout stays: it describes the machine, and the empty rows keep
        // their names. What the service said of itself stays as well - the
        // panel points at its log folder from it.
        self.status = None;
        self.status_at = None;
        self.now.iter_mut().for_each(|value| *value = None);
        self.controls = None;
        self.qualities.clear();
        self.held.clear();
        // The next session's hour and configuration are its own.
        self.hour_heard = false;
        self.configured = false;
    }

    /// How long frames may stay away, in milliseconds: three
    /// cycles of the configuration's, or of the default before it is read.
    fn overdue_limit(&self) -> u64 {
        let cycle = self
            .profiles
            .as_ref()
            .map(|profiles| profiles.cycle_ms)
            .filter(|cycle| *cycle > 0)
            .unwrap_or(DEFAULT_CYCLE_MS);
        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "three cycles of a few seconds"
        )]
        let limit = (GAP_CYCLES * f64::from(cycle)) as u64;
        limit
    }

    /// Since when no frame has come although the connection stands, once
    /// frames have stayed away for three cycles; none while they
    /// come. A lost connection is not counted here: it has its own panel.
    pub(crate) fn overdue_since(&self) -> Option<u64> {
        let from = self.heard_at.filter(|_| self.connected)?;
        (self.clock.now_ms() >= from.saturating_add(self.overdue_limit())).then_some(from)
    }

    /// In how many milliseconds the frames fall overdue, while they are
    /// still on time: when the frame is to be drawn again to say so, as the
    /// watchdog's timer went off.
    pub(crate) fn overdue_in(&self) -> Option<u64> {
        let from = self.heard_at.filter(|_| self.connected)?;
        let due = from.saturating_add(self.overdue_limit());
        let now = self.clock.now_ms();
        (now < due).then(|| due - now)
    }

    fn take_history(&mut self, history: &HistoryResult) {
        self.hour_heard = true;
        self.record.primed(history);
        self.extremes.primed(history);
    }
}

/// How many of this window's revisions the model keeps: more than a
/// window stores before the editor has read what came of them, which is
/// one or two.
pub(crate) const STORED_HERE_KEPT: usize = 32;

/// The bridge's listener: writes into the [`Model`] and wakes the window.
pub(crate) struct Feed {
    model: Arc<Mutex<Model>>,
    /// What has the window drawn again (ADR-0226): the event loop's proxy
    /// in the window (`window.rs`), nobody where nothing draws while the
    /// model fills.
    wake: Wake,
}

impl std::fmt::Debug for Feed {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.debug_struct("Feed").finish_non_exhaustive()
    }
}

impl Feed {
    /// A feed into this model, waking the window through `wake`.
    pub(crate) fn new(model: Arc<Mutex<Model>>, wake: Wake) -> Self {
        Self { model, wake }
    }

    /// A feed into this model that wakes nobody: for a model filled before
    /// it is drawn (`mock::model_at`), or watched in a test (`watch.rs`).
    #[cfg(test)]
    pub(crate) fn quiet(model: Arc<Mutex<Model>>) -> Self {
        Self::new(model, hwcockpit_ui_core::wake::nobody())
    }

    fn change(&self, change: impl FnOnce(&mut Model)) {
        change(&mut self.model.lock().unwrap_or_else(PoisonError::into_inner));
        // A window that has gone has nobody left to tell, and the wake then
        // does nothing.
        (self.wake)();
    }
}

impl Sink for Feed {
    fn connection(&self, connection: &Connection) {
        self.change(|model| model.take_connection(connection));
    }

    fn info(&self, info: &SystemInfo) {
        self.change(|model| model.info = Some(info.clone()));
    }

    fn status(&self, status: &SystemStatus) {
        self.change(|model| {
            model.status = Some(status.clone());
            model.status_at = Some(model.clock.now_ms());
        });
    }

    fn layout(&self, layout: &Layout) {
        self.change(|model| {
            model.sensors = crate::wiring::named(&layout.sensors, &*crate::words::current());
            model.now = vec![None; layout.sensors.len()];
            model.controls = None;
            model.qualities.clear();
            model.record.enumerated(layout);
            model.extremes.enumerated(layout);
            model.layout = Some(layout.clone());
        });
    }

    fn frame(&self, frame: &Frame) {
        self.change(|model| model.take_frame(frame));
    }

    fn history(&self, history: &HistoryResult) {
        self.change(|model| model.take_history(history));
    }

    fn config_changed(&self, _changed: &ConfigChanged) {
        self.change(|model| model.config_changes += 1);
    }

    fn calibration(&self, progress: &CalibrationProgress) {
        self.change(|model| model.calibration = Some(progress.clone()));
    }

    fn identify(&self, progress: &IdentifyProgress) {
        self.change(|model| model.identify = Some(progress.clone()));
    }

    fn proof(&self, progress: &ProofProgress) {
        self.change(|model| model.proof = Some(progress.clone()));
    }

    fn consent_requested(&self, request: &ConsentRequest) {
        self.change(|model| {
            model.consent = Some(request.clone());
            model.consents_heard += 1;
        });
    }

    fn profiles(&self, profiles: &Profiles) {
        self.change(|model| {
            // Told with the configuration while connected, and empty after
            // a loss (`run` in `bridge.rs`) - for the tray, which has
            // nothing to switch then. The window keeps what it last read
            // through an outage: the status bar goes on naming the profile
            // and the sampling rate.
            if model.connected {
                model.configured = true;
            } else if model.profiles.is_some() && *profiles == Profiles::default() {
                return;
            }
            model
                .record
                .configure(profiles.cycle_ms, profiles.history_minutes);
            model.profiles = Some(profiles.clone());
            // Read, or the connection gone: either way no refusal stands.
            model.unread = None;
        });
    }

    fn unread(&self, failure: &crate::bridge::Failure) {
        self.change(|model| model.unread = Some(failure.clone()));
    }

    fn stored_here(&self, revision: u64) {
        self.change(|model| {
            model.stored_here.push(revision);
            let over = model.stored_here.len().saturating_sub(STORED_HERE_KEPT);
            model.stored_here.drain(..over);
        });
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicU64, Ordering};

    use hwcockpit_ipc::Frame;

    use super::*;
    use crate::bridge::FailureCode;

    fn frame(t: u64) -> Frame {
        serde_json::from_value(serde_json::json!({
            "seq": 1, "t": t, "layout": 1, "s": [], "c": []
        }))
        .expect("a frame")
    }

    /// The moments the connection panel is told by: when the connection
    /// broke, set once per outage, and where the readings end.
    #[test]
    fn an_outage_is_dated_once_and_the_readings_end_at_the_last_frame() {
        let now = Arc::new(AtomicU64::new(1_000));
        let read = Arc::clone(&now);
        let mut model = Model {
            clock: Clock::of(move || read.load(Ordering::Relaxed)),
            ..Model::default()
        };
        let up = Connection {
            connected: true,
            ..Connection::default()
        };
        let down = Connection {
            connected: false,
            problem: Some(FailureCode::Unreachable),
            ..Connection::default()
        };
        model.take_connection(&up);
        model.take_frame(&frame(4_000));
        model.hour_heard = true;
        model.configured = true;
        model.controls = Some(Vec::new());
        now.store(4_150, Ordering::Relaxed);
        model.take_connection(&down);
        assert_eq!(model.lost_at, Some(4_150));
        assert_eq!(model.silent_since, Some(4_000));
        assert!(!model.hour_heard && !model.configured);
        assert_eq!(model.controls, None);
        // The bridge says it again at every try; the outage began once.
        now.store(6_150, Ordering::Relaxed);
        model.take_connection(&down);
        assert_eq!(model.lost_at, Some(4_150));
        // Back: neither moment holds.
        model.take_connection(&up);
        assert_eq!(model.lost_at, None);
        assert_eq!(model.silent_since, None);
    }

    /// Frames that stop while the connection stands are overdue after three
    /// cycles, counted from the last frame's arrival or from the connection
    /// coming up; the next frame ends it, and a lost connection is not
    /// counted.
    #[test]
    fn frames_that_stop_while_the_connection_stands_are_overdue_after_three_cycles() {
        let now = Arc::new(AtomicU64::new(10_000));
        let read = Arc::clone(&now);
        let mut model = Model {
            clock: Clock::of(move || read.load(Ordering::Relaxed)),
            ..Model::default()
        };
        let up = Connection {
            connected: true,
            ..Connection::default()
        };
        model.take_connection(&up);
        assert_eq!(model.overdue_since(), None);
        assert_eq!(model.overdue_in(), Some(3_000));
        // Nothing came since the connection: counted from it.
        now.store(13_000, Ordering::Relaxed);
        assert_eq!(model.overdue_since(), Some(10_000));
        // A frame ends it, and the count starts there.
        model.take_frame(&frame(13_000));
        assert_eq!(model.overdue_since(), None);
        now.store(15_999, Ordering::Relaxed);
        assert_eq!(model.overdue_since(), None);
        assert_eq!(model.overdue_in(), Some(1));
        now.store(16_000, Ordering::Relaxed);
        assert_eq!(model.overdue_since(), Some(13_000));
        // A configuration with a cycle of two seconds waits six.
        model.profiles = Some(Profiles {
            cycle_ms: 2_000,
            ..Profiles::default()
        });
        assert_eq!(model.overdue_since(), None);
        // Gone: the panel says it, not this.
        model.take_connection(&Connection::default());
        now.store(60_000, Ordering::Relaxed);
        assert_eq!(model.overdue_since(), None);
        assert_eq!(model.overdue_in(), None);
    }

    /// The live readings over a layout of the board's first temperature and
    /// fan and its first output, connected, the frames handed to the model
    /// as the bridge's feed hands them.
    mod live {
        use hwcockpit_ipc::Layout;
        use serde_json::{Value, json};

        use super::*;

        /// The first moment of the cases, in seconds.
        const T0: u64 = 1_791_788_760;

        /// The board's first temperature, fan and output, numbered `layout`.
        fn a_layout(layout: u64) -> Layout {
            serde_json::from_value(json!({
                "layout": layout,
                "sensors": [
                    { "id": "lpc/nct6798d/temp/0", "kind": "temperature", "name": "SYSTIN" },
                    { "id": "lpc/nct6798d/fan/0", "kind": "speed", "name": "Fan 1" },
                ],
                "controls": [
                    { "id": "lpc/nct6798d/pwm/0", "name": "Fan 1", "min_duty": 20,
                      "supports_zero": true, "stopping_needs_release": false, "writable": true },
                ],
            }))
            .expect("a layout")
        }

        /// A frame of layout 1 at `t` seconds, `parts` over it.
        fn reading(t: u64, parts: Value) -> Frame {
            let mut base = json!({
                "seq": t, "t": t * 1000, "layout": 1,
                "s": [44.0, 900.0], "c": [[40.0, "curve"]],
            });
            if let (Some(base), Value::Object(parts)) = (base.as_object_mut(), parts) {
                base.extend(parts);
            }
            serde_json::from_value(base).expect("a frame")
        }

        /// A connected model with the layout, fed as the bridge feeds it.
        fn started() -> (Arc<Mutex<Model>>, Feed) {
            let model = Arc::new(Mutex::new(Model::default()));
            let feed = Feed::quiet(Arc::clone(&model));
            feed.connection(&Connection {
                connected: true,
                ..Connection::default()
            });
            feed.layout(&a_layout(1));
            (model, feed)
        }

        fn lost() -> Connection {
            Connection {
                connected: false,
                ..Connection::default()
            }
        }

        /// What the frame says of a sensor's reading, by its identifier
        /// (`quality_of`).
        fn quality_of(model: &Model, id: &str) -> Option<ValueQuality> {
            let at = model.sensors.iter().position(|sensor| sensor.id == id)?;
            model.qualities.get(&at).cloned()
        }

        /// The temperature an output's curve holds, by its identifier
        /// (`held_for`).
        fn held_for(model: &Model, id: Option<&str>) -> Option<f64> {
            let at = model
                .layout
                .as_ref()?
                .controls
                .iter()
                .position(|control| Some(control.id.as_str()) == id);
            crate::curves::derivations::held_at(&model.held, at)
        }

        fn read(model: &Arc<Mutex<Model>>) -> std::sync::MutexGuard<'_, Model> {
            model.lock().unwrap_or_else(PoisonError::into_inner)
        }

        // What is the matter with a value (ADR-0117).

        /// "says nothing about any value of a frame without a list".
        #[test]
        fn a_frame_without_a_list_says_nothing_of_any_value() {
            let (model, feed) = started();
            feed.frame(&reading(T0, json!({ "s": [null, 900.0] })));
            let model = read(&model);
            assert!(model.qualities.is_empty());
            assert_eq!(model.qualities.get(&0), None);
            assert_eq!(quality_of(&model, "lpc/nct6798d/temp/0"), None);
        }

        /// "keeps per sensor what the newest frame says", and nothing for a
        /// sensor the layout does not list.
        #[test]
        fn what_the_newest_frame_says_of_a_value_is_kept_per_sensor() {
            let (model, feed) = started();
            feed.frame(&reading(
                T0,
                json!({
                    "s": [null, null],
                    "q": [
                        { "index": 0, "state": "stale", "last": 47.5, "since": (T0 - 4) * 1000 },
                        { "index": 1, "state": "missing" },
                    ],
                }),
            ));
            let model = read(&model);
            let stale = model.qualities.get(&0).expect("the first sensor's");
            assert_eq!(
                serde_json::to_value(stale).expect("written"),
                json!({ "index": 0, "state": "stale", "last": 47.5, "since": (T0 - 4) * 1000 })
            );
            let fan = quality_of(&model, "lpc/nct6798d/fan/0").expect("the fan's");
            assert_eq!(
                serde_json::to_value(fan.state).expect("written"),
                json!("missing")
            );
            assert_eq!(quality_of(&model, "lpc/nct6798d/temp/9"), None);
        }

        /// "forgets a value that is valid again".
        #[test]
        fn a_value_valid_again_is_forgotten() {
            let (model, feed) = started();
            feed.frame(&reading(
                T0,
                json!({ "s": [null, 900.0], "q": [{ "index": 0, "state": "missing" }] }),
            ));
            feed.frame(&reading(T0 + 1, json!({ "s": [44.0, 900.0] })));
            assert_eq!(read(&model).qualities.get(&0), None);
        }

        /// "drops it with the frame when the connection breaks" (the
        /// values).
        #[test]
        fn what_is_said_of_the_values_goes_with_the_connection() {
            let (model, feed) = started();
            feed.frame(&reading(
                T0,
                json!({ "s": [null, 900.0], "q": [{ "index": 0, "state": "missing" }] }),
            ));
            feed.connection(&lost());
            assert!(read(&model).qualities.is_empty());
        }

        // The temperature a curve holds (ADR-0120).

        /// "holds none for a frame without a list".
        #[test]
        fn a_frame_without_a_list_holds_nothing() {
            let (model, feed) = started();
            feed.frame(&reading(T0, json!({ "c": [[40.0, "curve"]] })));
            let model = read(&model);
            assert!(model.held.is_empty());
            assert_eq!(model.held.get(&0), None);
            assert_eq!(held_for(&model, Some("lpc/nct6798d/pwm/0")), None);
        }

        /// "keeps per output what the newest frame says", and nothing for
        /// an output the layout does not list or for none at all.
        #[test]
        fn what_the_newest_frame_holds_is_kept_per_output() {
            let (model, feed) = started();
            feed.frame(&reading(
                T0,
                json!({ "c": [[40.0, "curve"]], "h": [{ "index": 0, "celsius": 52.0 }] }),
            ));
            let model = read(&model);
            assert_eq!(model.held.get(&0).copied(), Some(52.0));
            assert_eq!(held_for(&model, Some("lpc/nct6798d/pwm/0")), Some(52.0));
            assert_eq!(held_for(&model, Some("lpc/nct6798d/pwm/9")), None);
            assert_eq!(held_for(&model, None), None);
        }

        /// "forgets it once the curve has taken the reading".
        #[test]
        fn what_a_curve_held_is_forgotten_once_it_takes_the_reading() {
            let (model, feed) = started();
            feed.frame(&reading(
                T0,
                json!({ "c": [[40.0, "curve"]], "h": [{ "index": 0, "celsius": 52.0 }] }),
            ));
            feed.frame(&reading(T0 + 1, json!({ "c": [[46.0, "curve"]] })));
            assert_eq!(read(&model).held.get(&0), None);
        }

        /// "drops it with the frame when the connection breaks" (held).
        #[test]
        fn what_a_curve_held_goes_with_the_connection() {
            let (model, feed) = started();
            feed.frame(&reading(
                T0,
                json!({ "c": [[40.0, "curve"]], "h": [{ "index": 0, "celsius": 52.0 }] }),
            ));
            feed.connection(&lost());
            assert!(read(&model).held.is_empty());
        }

        // The connection going away, and the hardware enumerated again.

        /// "takes the readings with it and keeps the names": no reading of
        /// before, no status, the layout kept.
        #[test]
        fn the_connection_going_takes_the_readings_and_keeps_the_names() {
            let (model, feed) = started();
            feed.frame(&reading(T0, json!({})));
            assert_eq!(read(&model).now, [Some(44.0), Some(900.0)]);
            feed.connection(&lost());
            let model = read(&model);
            assert_eq!(model.now, [None, None]);
            assert_eq!(model.controls, None);
            assert_eq!(model.status, None);
            assert_eq!(model.layout.as_ref().map(|layout| layout.layout), Some(1));
            assert_eq!(model.sensors.len(), 2);
        }

        /// "takes the new order and drops readings counted against the
        /// old".
        #[test]
        fn a_new_enumeration_takes_the_new_order_and_drops_the_old_readings() {
            let (model, feed) = started();
            feed.frame(&reading(T0, json!({})));
            let mut layout = a_layout(2);
            layout.sensors.truncate(1);
            layout.sensors[0].id = "lpc/nct6798d/temp/9".to_owned();
            layout.controls[0].id = "lpc/nct6798d/pwm/9".to_owned();
            feed.layout(&layout);
            let model = read(&model);
            assert_eq!(model.layout.as_ref().map(|layout| layout.layout), Some(2));
            assert_eq!(model.now, [None]);
            assert_eq!(model.controls, None);
        }

        /// "gives the record the new sensors, so the next cycle lands".
        #[test]
        fn a_new_enumeration_gives_the_record_its_sensors() {
            let (model, feed) = started();
            feed.layout(&a_layout(2));
            feed.frame(&reading(T0, json!({ "layout": 2, "s": [44.0, 1100.0] })));
            let model = read(&model);
            assert_eq!(model.record.recorded(), 1);
            assert_eq!(model.record.latest(&["lpc/nct6798d/temp/0"]), [Some(44.0)]);
        }
    }
}
