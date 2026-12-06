// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Helpers the tests of several modules share.
//!
//! Compiled only for tests. Nothing here has an opinion about HardwareCockpit; it
//! exists so that a test can have a directory of its own and a simulator it
//! can still reach after handing it to something else.

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Condvar, Mutex, PoisonError};
use std::time::{Duration, Instant};

use hwcockpit_engine::Readings;
use hwcockpit_engine::backend::mock::MockBackend;
use hwcockpit_engine::backend::{Backend, BackendError, Inventory, OriginalState, SensorSource};
use hwcockpit_engine::model::{ControlId, Duty};

/// A directory of its own per test, removed afterwards.
pub(crate) struct Scratch(PathBuf);

impl Scratch {
    /// Creates the directory.
    pub(crate) fn new() -> Self {
        static COUNTER: AtomicU32 = AtomicU32::new(0);
        let path = std::env::temp_dir().join(format!(
            "hwcockpit-test-{}-{}",
            std::process::id(),
            COUNTER.fetch_add(1, Ordering::Relaxed)
        ));
        std::fs::create_dir_all(&path).expect("scratch directory");
        Self(path)
    }

    /// Where a state file would go, including the `state` level the real one
    /// has - so the tests also cover creating it.
    pub(crate) fn store_path(&self) -> PathBuf {
        self.0.join("state").join("restore.json")
    }

    /// The directory itself.
    pub(crate) fn path(&self) -> &std::path::Path {
        &self.0
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// The simulator, still reachable after it has been handed to a backend set.
///
/// [`hwcockpit_engine::Backends`] takes ownership of what it holds and offers
/// no way back, which is right for the service and inconvenient for a test
/// that needs to act like a firmware halfway through.
#[derive(Debug, Clone)]
pub(crate) struct SharedMock(Arc<Mutex<MockBackend>>);

impl SharedMock {
    /// A new simulator, held by both sides.
    pub(crate) fn new() -> Self {
        Self(Arc::new(Mutex::new(MockBackend::new())))
    }

    /// Does something to the simulator behind the backend.
    pub(crate) fn with<T>(&self, action: impl FnOnce(&mut MockBackend) -> T) -> T {
        action(&mut self.0.lock().unwrap_or_else(PoisonError::into_inner))
    }
}

impl SensorSource for SharedMock {
    #[expect(
        clippy::unnecessary_literal_bound,
        reason = "signature comes from the trait; a real backend derives the identifier from the device"
    )]
    fn id(&self) -> &str {
        // The same prefix the simulator reports; a shared handle to it is
        // still it.
        "mock/board"
    }

    fn enumerate(&mut self) -> Result<Inventory, BackendError> {
        self.with(MockBackend::enumerate)
    }

    fn read(&mut self, out: &mut Readings) -> Result<(), BackendError> {
        self.with(|mock| mock.read(out))
    }
}

impl Backend for SharedMock {
    fn prepare(&mut self, control: &ControlId) -> Result<(), BackendError> {
        self.with(|mock| mock.prepare(control))
    }

    fn write(&mut self, control: &ControlId, duty: Duty) -> Result<(), BackendError> {
        self.with(|mock| mock.write(control, duty))
    }

    fn restore(&mut self, control: &ControlId) -> Result<(), BackendError> {
        self.with(|mock| mock.restore(control))
    }

    /// As the mainboard chip does: a bus another program holds is waited
    /// for until `deadline`, then asked once more. The lock is let go
    /// between two looks, so a test can free the bus meanwhile.
    fn restore_until(
        &mut self,
        control: &ControlId,
        deadline: Instant,
    ) -> Result<(), BackendError> {
        while self.with(|mock| mock.busy) && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(5));
        }
        self.restore(control)
    }

    fn displaced(&mut self) -> Vec<ControlId> {
        self.with(MockBackend::displaced)
    }

    fn recapture(&mut self) -> Vec<ControlId> {
        self.with(MockBackend::recapture)
    }

    fn saved_states(&self) -> Vec<(ControlId, OriginalState)> {
        self.with(|mock| mock.saved_states())
    }

    fn adopt(&mut self, control: &ControlId, state: &OriginalState) -> Result<(), BackendError> {
        self.with(|mock| mock.adopt(control, state))
    }

    fn as_found(
        &mut self,
        control: &ControlId,
        state: &OriginalState,
    ) -> Result<bool, BackendError> {
        self.with(|mock| mock.as_found(control, state))
    }
}

/// A start after a run that ended with the simulated fan driven at `duty`, up
/// to the moment the state is adopted: the file read and the fan's saved
/// state taken back by the simulator, nothing enumerated yet - where the
/// watch over the start begins (ADR-0256).
pub(crate) fn adopted(scratch: &Scratch, duty: Duty) -> (Shared, SharedMock) {
    use crate::machine::Machine;
    use crate::restore::{Driver, Store};

    let simulator = |mock: &SharedMock| {
        let mut backends = hwcockpit_engine::Backends::new();
        backends
            .add(Box::new(mock.clone()))
            .expect("the simulator is the only backend here");
        let (driver, _) = Driver::start(
            Store::at(scratch.store_path(), 1_700_000_000),
            &mut backends,
        );
        Machine::new(backends, driver)
    };
    {
        let mut dead = simulator(&SharedMock::new());
        dead.enumerate();
        dead.write(&MockBackend::control_id(), duty)
            .expect("the dead run drives the fan");
        // Dropped without `finish`: the run that ended badly.
    }
    let mock = SharedMock::new();
    let machine = Shared::new(simulator(&mock));
    (machine, mock)
}

// --- A calibration, the whole way through the control loop -----------------

use hwcockpit_platform::service::Stopping;

use crate::Regulating;
use crate::calibrating::{self, Desk};
use crate::history::Recorder;
use crate::ipc::{Board, Rescan};
use crate::machine::Shared;
use crate::settings::Settings;
use crate::watchdog::Heartbeat;

/// A source that can be held inside its read for as long as a test likes.
///
/// A drive spinning up and a vendor library that returns when it pleases both
/// look like this from the outside: a call that has been entered and has not
/// come back. What must be shown is that entering it costs nothing else - not a
/// cycle of the control loop, not the way the fans get back to their board.
pub(crate) struct Wedge {
    stuck: Arc<(Mutex<bool>, Condvar)>,
    entered: Arc<AtomicBool>,
    passes: Arc<AtomicU32>,
}

/// The handle a test steers a [`Wedge`] by.
#[derive(Clone)]
pub(crate) struct Held {
    stuck: Arc<(Mutex<bool>, Condvar)>,
    entered: Arc<AtomicBool>,
    passes: Arc<AtomicU32>,
}

impl Wedge {
    /// A source that answers, and the handle that can stop it answering.
    pub(crate) fn new() -> (Self, Held) {
        let held = Held {
            stuck: Arc::new((Mutex::new(false), Condvar::new())),
            entered: Arc::new(AtomicBool::new(false)),
            passes: Arc::new(AtomicU32::new(0)),
        };
        let wedge = Self {
            stuck: Arc::clone(&held.stuck),
            entered: Arc::clone(&held.entered),
            passes: Arc::clone(&held.passes),
        };
        (wedge, held)
    }

    /// The one sensor it offers.
    pub(crate) fn sensor() -> hwcockpit_engine::model::SensorId {
        hwcockpit_engine::model::SensorId::new("test/wedge/temp/1").expect("a well formed id")
    }
}

impl Held {
    /// Holds the source inside its next read, and waits until it is in there.
    ///
    /// Waiting matters: a test that only asked would be asserting about a
    /// source that might still be answering.
    pub(crate) fn hold(&self) {
        self.entered.store(false, Ordering::SeqCst);
        let (lock, changed) = &*self.stuck;
        *lock.lock().unwrap_or_else(PoisonError::into_inner) = true;
        changed.notify_all();
        let deadline = Instant::now() + Duration::from_secs(2);
        while Instant::now() < deadline && !self.inside_a_read() {
            std::thread::sleep(Duration::from_millis(2));
        }
    }

    /// Lets it out again.
    pub(crate) fn release(&self) {
        let (lock, changed) = &*self.stuck;
        *lock.lock().unwrap_or_else(PoisonError::into_inner) = false;
        changed.notify_all();
    }

    /// Whether a read has entered the block and not come out.
    pub(crate) fn inside_a_read(&self) -> bool {
        self.entered.load(Ordering::SeqCst)
    }

    /// How many reads have completed.
    pub(crate) fn passes(&self) -> u32 {
        self.passes.load(Ordering::SeqCst)
    }
}

impl SensorSource for Wedge {
    #[expect(
        clippy::unnecessary_literal_bound,
        reason = "signature comes from the trait; a real source derives the identifier from the device"
    )]
    fn id(&self) -> &str {
        "test/wedge"
    }

    fn enumerate(&mut self) -> Result<Inventory, BackendError> {
        Ok(Inventory {
            sensors: vec![hwcockpit_engine::backend::SensorDescriptor {
                wiring: None,
                id: Wedge::sensor(),
                kind: hwcockpit_engine::model::SensorKind::Temperature,
                name: "Wedge".to_owned(),
            }],
            controls: Vec::new(),
        })
    }

    fn read(&mut self, out: &mut Readings) -> Result<(), BackendError> {
        let (lock, changed) = &*self.stuck;
        let mut stuck = lock.lock().unwrap_or_else(PoisonError::into_inner);
        while *stuck {
            self.entered.store(true, Ordering::SeqCst);
            stuck = changed.wait(stuck).unwrap_or_else(PoisonError::into_inner);
        }
        drop(stuck);
        self.entered.store(false, Ordering::SeqCst);
        out.set(
            Wedge::sensor(),
            hwcockpit_engine::model::SensorValue::valid(42.0),
        );
        self.passes.fetch_add(1, Ordering::SeqCst);
        Ok(())
    }
}

/// A calibration that holds each step for milliseconds rather than seconds.
///
/// The loops in these tests run every millisecond against fans that are where
/// they are told to be at once; the five seconds a real fan needs would make a
/// test of a whole ramp take minutes.
pub(crate) fn quick_procedure() -> hwcockpit_engine::calibration::Settings {
    hwcockpit_engine::calibration::Settings {
        settle: Duration::from_millis(5),
        ..hwcockpit_engine::calibration::Settings::default()
    }
}

/// Waits for a condition, or gives up after two seconds.
///
/// A fixed sleep would be either flaky or slow; this is neither.
pub(crate) fn waited_for(mut what: impl FnMut() -> bool) -> bool {
    let deadline = Instant::now() + Duration::from_secs(2);
    while Instant::now() < deadline {
        if what() {
            return true;
        }
        std::thread::sleep(Duration::from_millis(2));
    }
    what()
}

/// A sampler set with nothing in it.
///
/// Every test here drives the simulator, which is written and therefore lives
/// behind the hardware lock rather than on a sampler thread.
pub(crate) fn nothing_sampled() -> hwcockpit_engine::sampling::Sampling {
    hwcockpit_engine::sampling::Sampling::start(Vec::new(), &[], Duration::from_millis(1))
        .expect("an empty set of sources collides with nothing")
}

/// How a calibration went, as a window watching it would have seen it.
pub(crate) struct Watched {
    /// The news it ended with.
    pub(crate) last: Option<hwcockpit_ipc::CalibrationProgress>,
    /// The fastest speed reported while it ran.
    pub(crate) fastest: f32,
    /// Every news it gave while it ran, as far as the watcher saw them - the
    /// desk keeps the latest only.
    pub(crate) running: Vec<hwcockpit_ipc::CalibrationProgress>,
}

/// Runs the loop until the calibration it was asked for has ended.
///
/// A watcher does what a window does: it keeps the lease alive, reads the
/// news, and - if `cancel_at` is given - sends `calibration.cancel` once
/// that much news has gone by.
pub(crate) fn run_a_calibration(
    machine: &Shared,
    inventory: &Inventory,
    settings: &Settings,
    run: calibrating::Run,
    cancel_at: Option<u64>,
) -> Watched {
    run_a_calibration_under(
        machine,
        inventory,
        settings,
        run,
        cancel_at,
        crate::emergency::for_simulator(),
    )
}

/// [`run_a_calibration`], under the emergency rule `given` rather than the
/// simulator's.
pub(crate) fn run_a_calibration_under(
    machine: &Shared,
    inventory: &Inventory,
    settings: &Settings,
    run: calibrating::Run,
    cancel_at: Option<u64>,
    given: crate::emergency::Given,
) -> Watched {
    let desk = Desk::new();
    assert_eq!(desk.request(run, Instant::now()), calibrating::Claim::Taken);
    let stopping = Stopping::new();

    let watcher = {
        let desk = desk.clone();
        let asker = stopping.clone();
        std::thread::spawn(move || {
            let deadline = Instant::now() + Duration::from_secs(60);
            let mut watched = Watched {
                last: None,
                fastest: 0.0,
                running: Vec::new(),
            };
            let mut seen = 0;
            while Instant::now() < deadline {
                desk.renew(1, Instant::now());
                let (seq, news) = desk.news();
                if seq != seen {
                    seen = seq;
                    if let Some(calibrating::News::Calibration(news)) = news {
                        if news.state != hwcockpit_ipc::CalibrationState::Running {
                            watched.last = Some(news);
                            break;
                        }
                        watched.fastest = watched.fastest.max(news.rpm.unwrap_or(0.0));
                        watched.running.push(news);
                    }
                    if cancel_at.is_some_and(|at| seq >= at) {
                        desk.cancel(calibrating::Kind::Calibration);
                    }
                }
                std::thread::sleep(Duration::from_millis(1));
            }
            asker.ask();
            watched
        })
    };

    Regulating {
        machine,
        heartbeat: &Heartbeat::new(),
        board: &Board::new(),
        history: &Recorder::new(60, 1000),
        settings,
        calibrations: &desk,
        rescan: &Rescan::default(),
        released: &crate::ipc::Release::default(),
        reclaim: &crate::ipc::Reclaim::default(),
        anchored: &crate::slots::Anchored::default(),
        emergency: Some(given),
        devices: crate::emergency::Devices::default(),
        guarded: true,
        secured: true,
        cycle_ms: 1,
        // No source that only reads: the simulator is writable and lives in
        // the machine. An empty set still exercises the path the loop takes
        // through it every cycle.
        sampling: &nothing_sampled(),
    }
    .run(inventory, &stopping);
    watcher.join().expect("the watcher should not panic")
}

/// Starts the calibration it was asked for and stops the loop at its first
/// step, as the service's stop does (`Bench::abandon`), and returns the news
/// the desk was left with.
pub(crate) fn stop_a_calibration_under_way(
    machine: &Shared,
    inventory: &Inventory,
    settings: &Settings,
    run: calibrating::Run,
) -> Option<calibrating::News> {
    let desk = Desk::new();
    assert_eq!(desk.request(run, Instant::now()), calibrating::Claim::Taken);
    let stopping = Stopping::new();

    let watcher = {
        let desk = desk.clone();
        let asker = stopping.clone();
        std::thread::spawn(move || {
            let deadline = Instant::now() + Duration::from_secs(60);
            while Instant::now() < deadline {
                desk.renew(1, Instant::now());
                if matches!(desk.news().1, Some(calibrating::News::Calibration(_))) {
                    break;
                }
                std::thread::sleep(Duration::from_millis(1));
            }
            asker.ask();
        })
    };

    Regulating {
        machine,
        heartbeat: &Heartbeat::new(),
        board: &Board::new(),
        history: &Recorder::new(60, 1000),
        settings,
        calibrations: &desk,
        rescan: &Rescan::default(),
        released: &crate::ipc::Release::default(),
        reclaim: &crate::ipc::Reclaim::default(),
        anchored: &crate::slots::Anchored::default(),
        emergency: Some(crate::emergency::for_simulator()),
        devices: crate::emergency::Devices::default(),
        guarded: true,
        secured: true,
        cycle_ms: 1,
        sampling: &nothing_sampled(),
    }
    .run(inventory, &stopping);
    watcher.join().expect("the watcher should not panic");
    desk.news().1
}

/// Runs the loop until the identification it was asked for has ended, and
/// returns how it ended - done with its followers, or aborted.
///
/// Settles and measures a single cycle per duty: the simulated fans follow at
/// once, and the test is about who follows, not how fast.
pub(crate) fn run_an_identification(
    machine: &Shared,
    inventory: &Inventory,
    settings: &Settings,
    control: ControlId,
) -> Option<hwcockpit_ipc::IdentifyProgress> {
    run_an_identification_seen(machine, inventory, settings, control).0
}

/// [`run_an_identification`], with every news it gave while it ran, as far
/// as the watcher saw them.
pub(crate) fn run_an_identification_seen(
    machine: &Shared,
    inventory: &Inventory,
    settings: &Settings,
    control: ControlId,
) -> (
    Option<hwcockpit_ipc::IdentifyProgress>,
    Vec<hwcockpit_ipc::IdentifyProgress>,
) {
    let sensors = inventory
        .sensors
        .iter()
        .filter(|sensor| sensor.kind == hwcockpit_engine::model::SensorKind::Speed)
        .map(|sensor| sensor.id.clone())
        .collect();
    let desk = Desk::new();
    let probe = calibrating::Probe {
        control,
        sensors,
        settings: hwcockpit_engine::identify::Settings {
            settle: Duration::from_millis(2),
            measure: Duration::from_millis(2),
            ..hwcockpit_engine::identify::Settings::default()
        },
        session: 1,
    };
    assert_eq!(
        desk.request_job(calibrating::Job::Identify(probe), Instant::now()),
        calibrating::Claim::Taken
    );
    let stopping = Stopping::new();

    let watcher = {
        let desk = desk.clone();
        let asker = stopping.clone();
        std::thread::spawn(move || {
            let deadline = Instant::now() + Duration::from_secs(60);
            let mut last = None;
            let mut running = Vec::new();
            let mut seen = 0;
            while Instant::now() < deadline {
                desk.renew(1, Instant::now());
                let (seq, news) = desk.news();
                if seq != seen
                    && let Some(calibrating::News::Identification(news)) = news
                {
                    seen = seq;
                    if news.state != hwcockpit_ipc::IdentifyState::Running {
                        last = Some(news);
                        break;
                    }
                    running.push(news);
                }
                std::thread::sleep(Duration::from_millis(1));
            }
            asker.ask();
            (last, running)
        })
    };

    Regulating {
        machine,
        heartbeat: &Heartbeat::new(),
        board: &Board::new(),
        history: &Recorder::new(60, 1000),
        settings,
        calibrations: &desk,
        rescan: &Rescan::default(),
        released: &crate::ipc::Release::default(),
        reclaim: &crate::ipc::Reclaim::default(),
        anchored: &crate::slots::Anchored::default(),
        emergency: Some(crate::emergency::for_simulator()),
        devices: crate::emergency::Devices::default(),
        guarded: true,
        secured: true,
        cycle_ms: 1,
        // No source that only reads: the simulator is writable and lives in
        // the machine. An empty set still exercises the path the loop takes
        // through it every cycle.
        sampling: &nothing_sampled(),
    }
    .run(inventory, &stopping);
    watcher.join().expect("the watcher should not panic")
}

/// A proof run's parts held for milliseconds: what the simulator, which
/// follows at once, needs.
pub(crate) fn quick_proof() -> hwcockpit_engine::proof::Settings {
    hwcockpit_engine::proof::Settings {
        watch: Duration::from_millis(20),
        settle: Duration::from_millis(10),
        measure: Duration::from_millis(10),
        returned_for: Duration::from_millis(5),
        return_within: Duration::from_secs(5),
        ..hwcockpit_engine::proof::Settings::default()
    }
}

/// [`run_a_proof_seen`], driven to this duty from where the output stands, with
/// these sources that only read beside the machine - the speed of a
/// graphics card's fan, read on a sampler as the service reads it.
pub(crate) fn run_a_proof_with(
    machine: &Shared,
    inventory: &Inventory,
    settings: &Settings,
    (control, tachometer): (ControlId, hwcockpit_engine::model::SensorId),
    witness: crate::proving::Witness,
    ((duty, standing, proof), sampling): (
        (Duty, Option<f32>, hwcockpit_engine::proof::Settings),
        &hwcockpit_engine::sampling::Sampling,
    ),
) -> (Option<hwcockpit_ipc::ProofProgress>, u64) {
    let (last, _, layout) = run_a_proof_seen_with(
        machine,
        inventory,
        settings,
        (control, tachometer),
        witness,
        ((duty, standing, proof), sampling),
    );
    (last, layout)
}

/// Runs one proof run (ADR-0173) of `control` through the loop, its parts held
/// for milliseconds, and returns the last news it gave, every news it gave
/// while it ran, in order, and the number of the layout the board published
/// last.
pub(crate) fn run_a_proof_seen(
    machine: &Shared,
    inventory: &Inventory,
    settings: &Settings,
    (control, tachometer): (ControlId, hwcockpit_engine::model::SensorId),
    witness: crate::proving::Witness,
) -> (
    Option<hwcockpit_ipc::ProofProgress>,
    Vec<hwcockpit_ipc::ProofProgress>,
    u64,
) {
    run_a_proof_seen_with(
        machine,
        inventory,
        settings,
        (control, tachometer),
        witness,
        ((Duty::new(100.0), None, quick_proof()), &nothing_sampled()),
    )
}

/// [`run_a_proof_with`], with every news it gave while it ran.
fn run_a_proof_seen_with(
    machine: &Shared,
    inventory: &Inventory,
    settings: &Settings,
    (control, tachometer): (ControlId, hwcockpit_engine::model::SensorId),
    witness: crate::proving::Witness,
    ((duty, standing, proof), sampling): (
        (Duty, Option<f32>, hwcockpit_engine::proof::Settings),
        &hwcockpit_engine::sampling::Sampling,
    ),
) -> (
    Option<hwcockpit_ipc::ProofProgress>,
    Vec<hwcockpit_ipc::ProofProgress>,
    u64,
) {
    let desk = Desk::new();
    let board = Board::new();
    let trial = calibrating::Trial {
        control,
        tachometer,
        duty,
        standing,
        settings: proof,
        session: 1,
        witness,
    };
    assert_eq!(
        desk.request_job(calibrating::Job::Prove(Box::new(trial)), Instant::now()),
        calibrating::Claim::Taken
    );
    let stopping = Stopping::new();

    // Only waits for the end, to stop the loop: what the run said on the way
    // is read from the desk's journal afterwards, since a part that lasts a
    // cycle of a millisecond is gone before a watcher that was not scheduled
    // in time asks.
    let watcher = {
        let desk = desk.clone();
        let asker = stopping.clone();
        std::thread::spawn(move || {
            let deadline = Instant::now() + Duration::from_secs(60);
            while Instant::now() < deadline {
                desk.renew(1, Instant::now());
                if let (_, Some(calibrating::News::Proof(news))) = desk.news()
                    && news.state != hwcockpit_ipc::ProofState::Running
                {
                    // Long enough for the loop to act on what the end asked
                    // for, which happens at the top of its next pass.
                    std::thread::sleep(Duration::from_millis(100));
                    break;
                }
                std::thread::sleep(Duration::from_millis(1));
            }
            asker.ask();
        })
    };

    Regulating {
        machine,
        heartbeat: &Heartbeat::new(),
        board: &board,
        history: &Recorder::new(60, 1000),
        settings,
        calibrations: &desk,
        rescan: &Rescan::default(),
        released: &crate::ipc::Release::default(),
        reclaim: &crate::ipc::Reclaim::default(),
        anchored: &crate::slots::Anchored::default(),
        emergency: Some(crate::emergency::for_simulator()),
        devices: crate::emergency::Devices::default(),
        guarded: true,
        secured: true,
        cycle_ms: 1,
        sampling,
    }
    .run(inventory, &stopping);
    watcher.join().expect("the watcher should not panic");
    let mut running: Vec<_> = desk
        .told()
        .into_iter()
        .filter_map(|news| match news {
            calibrating::News::Proof(news) => Some(news),
            _ => None,
        })
        .collect();
    let last = running.pop_if(|news| news.state != hwcockpit_ipc::ProofState::Running);
    (last, running, board.layout_number())
}

// --- A graphics card's coolers, as the test machine's GT 1030 answers ------

use hwcockpit_hw::HwError;
use hwcockpit_hw::gpu::nvapi::{
    Cards, ControlTable, Coolers, Fan, FanControl, FanCooler, Memory, POLICY_AUTO, POLICY_MANUAL,
    STATUS_INVALID_HANDLE, Thermal,
};

/// What NVAPI answers a call a card does not support: `NotSupported`, as
/// the GT 1030 answers the newer coolers' interface and the GTX 1650 the
/// cooler settings.
const STATUS_NOT_SUPPORTED: i32 = -104;

/// The card's own automatic, as the GT 1030 reports it.
pub(crate) const POLICY_OWN: i32 = 16;

/// What the card is called.
const CARD_NAME: &str = "NVIDIA GeForce GT 1030";

/// Its PCI device identifier and subsystem: in the shape NVAPI answers them,
/// but made up - no dump of the test machine records them.
const CARD_IDENTIFIERS: (u32, u32) = (0x1D01_10DE, 0x85F4_1043);

/// The lowest a level may be set to, now and as delivered.
const LOWEST: i32 = 30;

/// The highest, now and as delivered.
const HIGHEST: i32 = 100;

/// The level the card reports while its own automatic has it: the card is
/// passive, and it reports its floor.
const OWN_LEVEL: i32 = 30;

/// One call that asked the card to change, as [`FakeCard::calls`] lists it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum CardCall {
    /// `set_level` with this level.
    SetLevel(i32),
    /// `hand_back` with this policy.
    HandBack(u32),
    /// `enumerate_again`.
    EnumerateAgain,
    /// `set_fan_controls`, one per entry of the table written, in its order.
    SetControl {
        /// The cooler's id.
        id: u32,
        /// The level written for it.
        level: u32,
        /// The mode written for it.
        mode: u32,
    },
}

/// The GeForce GTX 1650's name, PCI device identifier and subsystem: the
/// device as Windows names the card (`VEN_10DE DEV_1F82`,
/// `docs/03-hardware/register-dumps/nvapi-coolers-gtx1650-2026-10-21.txt`),
/// the subsystem made up - no record keeps it.
const GTX_1650: (&str, (u32, u32)) = ("NVIDIA GeForce GTX 1650", (0x1F82_10DE, 0x3FCA_1458));

/// One cooler of the newer interface, as the fake card keeps it.
#[derive(Debug, Clone, Copy)]
struct NewerCooler {
    /// The card's number for it.
    id: u32,
    /// The level its control entry holds.
    level: u32,
    /// The mode its control entry holds: 0 auto, 1 manual.
    mode: u32,
    /// The level the status reports while its own automatic has it.
    own_level: u32,
    /// The range a level may be in now, as the status reports it.
    lowest: u32,
    highest: u32,
    /// Its speed while its own automatic has it.
    own_rpm: u32,
}

impl NewerCooler {
    /// The GTX 1650's one cooler as it was found on 2026-10-21: id 1, mode 0
    /// with level 0 in its control, at 43 % and about 1990 rpm by its status,
    /// its range 41 to 100 %.
    fn as_found(id: u32) -> Self {
        Self {
            id,
            level: 0,
            mode: 0,
            own_level: 43,
            lowest: 41,
            highest: 100,
            own_rpm: 1990,
        }
    }

    /// The level the status reports: its own while its automatic has it,
    /// else the one set, within its range.
    fn shown(&self) -> u32 {
        if self.mode == 1 {
            self.level.clamp(self.lowest, self.highest)
        } else {
            self.own_level
        }
    }

    /// Its speed: made up, 40 rpm a point away from where its automatic
    /// holds it - unless the fan does not follow at all.
    fn rpm(&self, still: bool) -> u32 {
        if still {
            return self.own_rpm;
        }
        let away = i64::from(self.shown()) - i64::from(self.own_level);
        u32::try_from((i64::from(self.own_rpm) + away * 40).max(0)).unwrap_or(0)
    }
}

/// A graphics card that answers as the test machine's GeForce GT 1030 was
/// measured to answer (ADR-0175, ADR-0176), for the tests of a writer of its
/// coolers.
///
/// Measured on 2026-10-19
/// (`docs/03-hardware/register-dumps/nvapi-cooler-gt1030-2026-10-19.txt` and
/// `docs/03-hardware/register-dumps/nvapi-cooler-gt1030-auto-2026-10-19.txt`):
/// one cooler, found at level 30 with policy 16, its range 30 to 100. A level
/// set is taken with policy 1, "manual"; one below 30 is raised to 30 without
/// a word. Handed back with the policy it was found with (16), the card stays
/// at "manual", at 30; handed back with "auto" (32), it reports 16 again.
///
/// **Not measured, and taken as the simplest answer:** a level above 100 is
/// lowered to 100; a hand-back with any policy but "auto" is a level of
/// nought with "manual", as 16 was; a driver reset puts the card back to its
/// own automatic (ADR-0175: the card resets with its driver).
///
/// **What it reads** ([`Cards`]) is made up, in the shape `probe-nvapi` found
/// the card's answers on 2026-10-17 - everything but a power: one thermal
/// sensor, the core, at 35 °C in a range of -40 to 127; a hot spot among the
/// further thermal sensors, at 48 °C; the core's and the memory's clock;
/// 2 GiB of its own memory; the core's voltage. No tachometer, as the card
/// is passive, unless [`FakeCard::with_tachometer`] gives it one; the newer
/// coolers' interface refused with `NotSupported`, as the GT 1030 refuses
/// it (ADR-0041, context), unless [`FakeCard::with_fan_coolers`] answers it;
/// the cooler settings answered, unless
/// [`FakeCard::without_cooler_settings`] makes it refuse them as the GTX
/// 1650 does.
///
/// **The GeForce GTX 1650** ([`FakeCard::gtx_1650`]) answers as that card
/// was measured on 2026-10-21
/// (`docs/03-hardware/register-dumps/nvapi-coolers-gtx1650-2026-10-21.txt`):
/// no cooler settings (-104), no tachometer, and the newer interface with
/// one cooler, id 1, mode 0 with level 0 in its control and 43 % at about
/// 1990 rpm in its status, its range 41 to 100 %. **Not measured, and taken
/// as the simplest answer:** a table written is taken entry by entry as
/// written; at "manual" the status reports the level set within its range,
/// and the speed moves 40 rpm a point from where the card's automatic holds
/// it; at "auto" the status is back where it was found.
///
/// Clones are one card: a test keeps one to steer it by and hands the other
/// to what it tests.
#[derive(Clone)]
pub(crate) struct FakeCard(Arc<CardInner>);

struct CardInner {
    /// What the driver calls it.
    name: &'static str,
    /// Its PCI device identifier and subsystem: which model it is.
    identifiers: (u32, u32),
    state: Mutex<CardState>,
    /// Set while every call should stay inside, as a call into a driver
    /// that does not come back.
    stuck: (Mutex<bool>, Condvar),
    /// Set once a call is inside, held.
    entered: AtomicBool,
}

#[expect(
    clippy::struct_excessive_bools,
    reason = "each switch is one way a test makes the card answer, set and read alone"
)]
struct CardState {
    level: i32,
    policy: i32,
    /// Setting calls refused with `InvalidHandle`.
    refusing: bool,
    /// A hand-back with "auto" leaves the card at "manual".
    stays_manual: bool,
    /// The handle invalid, as after a driver reset, until the cards are
    /// enumerated again.
    reset: bool,
    /// Enumerated again, the cards that answer are others: the handle is not
    /// taken and stays invalid, as `Nvidia::enumerate_again` leaves it.
    others: bool,
    calls: Vec<CardCall>,
    /// What the tachometer reads, where the card has one.
    tachometer: Option<i32>,
    /// What the newer coolers' interface answers, where the card answers
    /// it; refused with `NotSupported` otherwise, as on the GT 1030.
    fan_coolers: Option<Vec<FanCooler>>,
    /// The status the cooler settings are refused with, where they are:
    /// `NotSupported` on the GTX 1650.
    cooler_settings_refused: Option<i32>,
    /// The coolers of the newer interface, status and control, where the
    /// card answers it as the GTX 1650 does; this takes the place of
    /// `fan_coolers` then.
    newer: Option<Vec<NewerCooler>>,
    /// A table written is taken and nothing changes.
    deaf_to_controls: bool,
    /// The fans keep their speed whatever the level.
    still: bool,
    /// A table written moves a cooler it did not change, as a driver that
    /// moved a cooler nobody asked it to would.
    moves_another: bool,
    /// `set_fan_controls` refused with `NotSupported`.
    refuses_controls: bool,
    /// The PCI bus `NvAPI_GPU_GetBusId` answers, where it answers; refused with
    /// `NotSupported` otherwise (ADR-0228).
    bus: Option<u32>,
}

impl FakeCard {
    /// The card as it was found on 2026-10-19: level 30, its own automatic.
    pub(crate) fn new() -> Self {
        Self::of_model(CARD_IDENTIFIERS)
    }

    /// The GeForce GTX 1650 as it was found on 2026-10-21 (the type's head).
    pub(crate) fn gtx_1650() -> Self {
        let (name, identifiers) = GTX_1650;
        let card = Self::named(name, identifiers).without_cooler_settings();
        card.with(|state| state.newer = Some(vec![NewerCooler::as_found(1)]));
        card
    }

    /// The same card answering the newer interface's status and control as
    /// well, with the GTX 1650's one cooler: a card that answers both
    /// interfaces (ADR-0188).
    pub(crate) fn with_control_table(self) -> Self {
        self.with(|state| state.newer = Some(vec![NewerCooler::as_found(1)]));
        self
    }

    /// The same card with a second cooler of the newer interface, id 2,
    /// found as the first.
    pub(crate) fn with_second_cooler(self) -> Self {
        self.with(|state| {
            if let Some(coolers) = state.newer.as_mut() {
                coolers.push(NewerCooler::as_found(2));
            }
        });
        self
    }

    /// The same card, saying it is another model: another PCI device
    /// identifier and subsystem.
    pub(crate) fn of_model(identifiers: (u32, u32)) -> Self {
        Self::named(CARD_NAME, identifiers)
    }

    fn named(name: &'static str, identifiers: (u32, u32)) -> Self {
        Self(Arc::new(CardInner {
            name,
            identifiers,
            state: Mutex::new(CardState {
                level: OWN_LEVEL,
                policy: POLICY_OWN,
                refusing: false,
                stays_manual: false,
                reset: false,
                others: false,
                calls: Vec::new(),
                tachometer: None,
                fan_coolers: None,
                cooler_settings_refused: None,
                newer: None,
                deaf_to_controls: false,
                still: false,
                moves_another: false,
                refuses_controls: false,
                bus: None,
            }),
            stuck: (Mutex::new(false), Condvar::new()),
            entered: AtomicBool::new(false),
        }))
    }

    /// The same card, answering that it sits on this PCI bus (ADR-0228).
    pub(crate) fn on_bus(self, bus: u32) -> Self {
        self.with(|state| state.bus = Some(bus));
        self
    }

    /// Another program sets a cooler of the newer interface: its control
    /// entry's level and mode.
    pub(crate) fn foreign_control(&self, id: u32, level: u32, mode: u32) {
        self.with(|state| {
            if let Some(cooler) = state
                .newer
                .iter_mut()
                .flatten()
                .find(|cooler| cooler.id == id)
            {
                cooler.level = level;
                cooler.mode = mode;
            }
        });
    }

    /// The level and mode the control entry of cooler `id` holds now,
    /// without a call.
    pub(crate) fn control(&self, id: u32) -> Option<(u32, u32)> {
        self.with(|state| {
            state
                .newer
                .iter()
                .flatten()
                .find(|cooler| cooler.id == id)
                .map(|cooler| (cooler.level, cooler.mode))
        })
    }

    /// While set, a table written is taken and nothing changes.
    pub(crate) fn deaf_to_controls(&self, deaf: bool) {
        self.with(|state| state.deaf_to_controls = deaf);
    }

    /// While set, the fans keep their speed whatever the level.
    pub(crate) fn fans_stand_still(&self, still: bool) {
        self.with(|state| state.still = still);
    }

    /// While set, a table written moves a cooler it did not change.
    pub(crate) fn move_another_on_write(&self, moves: bool) {
        self.with(|state| state.moves_another = moves);
    }

    /// While set, `set_fan_controls` is refused with `NotSupported`.
    pub(crate) fn refuse_set_control(&self, refusing: bool) {
        self.with(|state| state.refuses_controls = refusing);
    }

    /// The same card with a tachometer, reading this speed.
    pub(crate) fn with_tachometer(self, rpm: i32) -> Self {
        self.with(|state| state.tachometer = Some(rpm));
        self
    }

    /// The same card answering the newer coolers' interface with these
    /// coolers - the speed and level of each.
    pub(crate) fn with_fan_coolers(self, coolers: Vec<FanCooler>) -> Self {
        self.answer_fan_coolers(Some(coolers));
        self
    }

    /// What the newer coolers' interface answers from now on; `None`
    /// refuses it with `NotSupported`.
    pub(crate) fn answer_fan_coolers(&self, coolers: Option<Vec<FanCooler>>) {
        self.with(|state| state.fan_coolers = coolers);
    }

    /// The same card refusing the cooler settings with `NotSupported`, as
    /// the GeForce GTX 1650 does (2026-10-21).
    pub(crate) fn without_cooler_settings(self) -> Self {
        self.with(|state| state.cooler_settings_refused = Some(STATUS_NOT_SUPPORTED));
        self
    }

    /// Holds the next call to the card inside, and every one after it,
    /// until [`FakeCard::release`]. Does not wait for one to arrive; see
    /// [`FakeCard::inside`].
    pub(crate) fn hold(&self) {
        let (lock, changed) = &self.0.stuck;
        *lock.lock().unwrap_or_else(PoisonError::into_inner) = true;
        changed.notify_all();
    }

    /// Lets the held calls out again.
    pub(crate) fn release(&self) {
        let (lock, changed) = &self.0.stuck;
        *lock.lock().unwrap_or_else(PoisonError::into_inner) = false;
        changed.notify_all();
    }

    /// Whether a call is inside the card, held, and has not come out.
    pub(crate) fn inside(&self) -> bool {
        self.0.entered.load(Ordering::SeqCst)
    }

    /// Refuses `set_level` and `hand_back` with `InvalidHandle` (-8) while
    /// set; the card still reads.
    pub(crate) fn refuse(&self, refusing: bool) {
        self.with(|state| state.refusing = refusing);
    }

    /// Another program sets the cooler: a level and a policy, as they are,
    /// without the raising a call through the interface gets.
    pub(crate) fn foreign(&self, level: i32, policy: i32) {
        self.with(|state| {
            state.level = level;
            state.policy = policy;
        });
    }

    /// While set, a hand-back with "auto" leaves the card at "manual" - as
    /// handing back with 16 does - instead of returning it to 16.
    pub(crate) fn stay_manual_after_auto(&self, stays: bool) {
        self.with(|state| state.stays_manual = stays);
    }

    /// A driver reset: every call through the card's handle is refused with
    /// `InvalidHandle` (-8) until the cards are enumerated again, and the
    /// card is back with its own automatic.
    pub(crate) fn reset(&self) {
        self.with(|state| {
            state.reset = true;
            state.level = OWN_LEVEL;
            state.policy = POLICY_OWN;
            for cooler in state.newer.iter_mut().flatten() {
                cooler.level = 0;
                cooler.mode = 0;
            }
        });
    }

    /// While set, enumerating the cards again answers that they are not the
    /// ones from before, and a reset's invalid handle stays invalid.
    pub(crate) fn come_back_as_others(&self, others: bool) {
        self.with(|state| state.others = others);
    }

    /// The level and policy the card reports now, without a call.
    pub(crate) fn state(&self) -> (i32, i32) {
        self.with(|state| (state.level, state.policy))
    }

    /// Every call that asked the card to change, in order.
    pub(crate) fn calls(&self) -> Vec<CardCall> {
        self.with(|state| state.calls.clone())
    }

    fn with<T>(&self, action: impl FnOnce(&mut CardState) -> T) -> T {
        action(&mut self.0.state.lock().unwrap_or_else(PoisonError::into_inner))
    }

    /// Stays here while the card is held.
    fn wait_while_held(&self) {
        let (lock, changed) = &self.0.stuck;
        let mut stuck = lock.lock().unwrap_or_else(PoisonError::into_inner);
        while *stuck {
            self.0.entered.store(true, Ordering::SeqCst);
            stuck = changed.wait(stuck).unwrap_or_else(PoisonError::into_inner);
        }
        drop(stuck);
        self.0.entered.store(false, Ordering::SeqCst);
    }

    /// A call through the card's handle: held where the card is held,
    /// refused where a reset left the handle invalid - with the status
    /// `nvapi.rs` reports for the same refusal.
    fn call<T>(
        &self,
        card: usize,
        what: &'static str,
        action: impl FnOnce(&mut CardState) -> Result<T, HwError>,
    ) -> Result<T, HwError> {
        self.wait_while_held();
        if card != 0 {
            return Err(HwError::NotFound(format!("no card {card}")));
        }
        self.with(|state| {
            if state.reset {
                return Err(refused(what));
            }
            action(state)
        })
    }

    /// A setting call: [`FakeCard::call`], for the one cooler there is, and
    /// refused while the card refuses.
    fn setting(
        &self,
        card: usize,
        cooler: usize,
        call: CardCall,
        action: impl FnOnce(&mut CardState),
    ) -> Result<(), HwError> {
        self.call(card, "cooler levels", |state| {
            state.calls.push(call);
            if cooler != 0 {
                return Err(HwError::NotFound(format!("no cooler {cooler}")));
            }
            if state.refusing {
                return Err(refused("cooler levels"));
            }
            action(state);
            Ok(())
        })
    }
}

/// What NVAPI's refusal with `InvalidHandle` reads as.
fn refused(what: &'static str) -> HwError {
    HwError::Refused {
        what,
        status: STATUS_INVALID_HANDLE,
    }
}

/// "Manual" as a cooler reports it.
fn manual() -> i32 {
    i32::try_from(POLICY_MANUAL).unwrap_or(1)
}

impl Coolers for FakeCard {
    fn card_count(&self) -> usize {
        1
    }

    fn card_name(&self, card: usize) -> Option<String> {
        (card == 0).then(|| self.0.name.to_owned())
    }

    fn identifiers(&self, card: usize) -> Result<(u32, u32), HwError> {
        let identifiers = self.0.identifiers;
        self.call(card, "NvAPI_GPU_GetPCIIdentifiers", |_| Ok(identifiers))
    }

    fn fans(&self, card: usize) -> Result<Vec<Fan>, HwError> {
        self.call(card, "cooler settings", |state| {
            if let Some(status) = state.cooler_settings_refused {
                return Err(HwError::Refused {
                    what: "cooler settings",
                    status,
                });
            }
            Ok(vec![Fan {
                level_percent: state.level,
                lowest: LOWEST,
                highest: HIGHEST,
                default_lowest: LOWEST,
                default_highest: HIGHEST,
                policy: state.policy,
                control: 2,
                active: false,
            }])
        })
    }

    fn set_level(&self, card: usize, cooler: usize, percent: i32) -> Result<(), HwError> {
        self.setting(card, cooler, CardCall::SetLevel(percent), |state| {
            state.level = percent.clamp(LOWEST, HIGHEST);
            state.policy = manual();
        })
    }

    fn hand_back(&self, card: usize, cooler: usize, policy: u32) -> Result<(), HwError> {
        self.setting(card, cooler, CardCall::HandBack(policy), |state| {
            if policy == POLICY_AUTO && !state.stays_manual {
                state.level = OWN_LEVEL;
                state.policy = POLICY_OWN;
            } else {
                // A level of nought, raised to the floor, with "manual".
                state.level = LOWEST;
                state.policy = manual();
            }
        })
    }

    fn enumerate_again(&self) -> Result<bool, HwError> {
        self.wait_while_held();
        Ok(self.with(|state| {
            state.calls.push(CardCall::EnumerateAgain);
            if state.others {
                return false;
            }
            state.reset = false;
            true
        }))
    }

    fn fan_coolers(&self, card: usize) -> Result<Vec<FanCooler>, HwError> {
        self.call(card, "fan coolers status", |state| {
            if let Some(coolers) = &state.newer {
                let still = state.still;
                return Ok(coolers
                    .iter()
                    .map(|cooler| FanCooler {
                        id: cooler.id,
                        rpm: cooler.rpm(still),
                        level: cooler.shown(),
                        lowest: cooler.lowest,
                        highest: cooler.highest,
                    })
                    .collect());
            }
            state.fan_coolers.clone().ok_or(HwError::Refused {
                what: "fan coolers status",
                status: STATUS_NOT_SUPPORTED,
            })
        })
    }

    fn fan_control_table(&self, card: usize) -> Result<ControlTable, HwError> {
        self.call(card, "fan coolers control", |state| {
            let coolers = state.newer.as_ref().ok_or(HwError::Refused {
                what: "fan coolers control",
                status: STATUS_NOT_SUPPORTED,
            })?;
            let entries: Vec<FanControl> = coolers
                .iter()
                .map(|cooler| FanControl {
                    id: cooler.id,
                    level: cooler.level,
                    mode: cooler.mode,
                })
                .collect();
            Ok(ControlTable::of(&entries))
        })
    }

    fn set_fan_controls(&self, card: usize, table: &ControlTable) -> Result<(), HwError> {
        self.call(card, "fan coolers set control", |state| {
            let entries = table.entries();
            state
                .calls
                .extend(entries.iter().map(|entry| CardCall::SetControl {
                    id: entry.id,
                    level: entry.level,
                    mode: entry.mode,
                }));
            if state.refusing {
                return Err(refused("fan coolers set control"));
            }
            let (deaf, moves) = (state.deaf_to_controls, state.moves_another);
            let refuses = state.refuses_controls;
            let Some(coolers) = state.newer.as_mut() else {
                return Err(HwError::Refused {
                    what: "fan coolers set control",
                    status: STATUS_NOT_SUPPORTED,
                });
            };
            if refuses {
                return Err(HwError::Refused {
                    what: "fan coolers set control",
                    status: STATUS_NOT_SUPPORTED,
                });
            }
            if deaf {
                return Ok(());
            }
            let mut untouched = Vec::new();
            for cooler in coolers.iter_mut() {
                match entries.iter().find(|entry| entry.id == cooler.id) {
                    Some(entry) if (entry.level, entry.mode) != (cooler.level, cooler.mode) => {
                        cooler.level = entry.level;
                        cooler.mode = entry.mode;
                    }
                    _ => untouched.push(cooler.id),
                }
            }
            if moves
                && let Some(other) = coolers
                    .iter_mut()
                    .find(|cooler| untouched.contains(&cooler.id))
            {
                other.mode = 1;
                other.level = other.level.saturating_add(7);
            }
            Ok(())
        })
    }
}

/// The core's temperature the card reads, and the hot spot's.
const CORE_CELSIUS: i32 = 35;
const HOT_SPOT_CELSIUS: i32 = 48;

impl Cards for FakeCard {
    fn names(&self) -> Vec<String> {
        vec![self.0.name.to_owned()]
    }

    fn thermals(&self, card: usize) -> Result<Vec<Thermal>, HwError> {
        self.call(card, "NvAPI_GPU_GetThermalSettings", |_| {
            Ok(vec![Thermal {
                target: 1,
                controller: 1,
                celsius: CORE_CELSIUS,
                lowest: -40,
                highest: 127,
            }])
        })
    }

    fn tachometer(&self, card: usize) -> Result<Option<i32>, HwError> {
        self.call(card, "NvAPI_GPU_GetTachReading", |state| {
            Ok(state.tachometer)
        })
    }

    fn memory(&self, card: usize) -> Result<Memory, HwError> {
        self.call(card, "NvAPI_GPU_GetMemoryInfoEx", |_| {
            Ok(Memory {
                dedicated: 2 << 30,
                available_dedicated: 2 << 30,
                current_available_dedicated: 1 << 30,
                system: 0,
                shared_system: 4 << 30,
            })
        })
    }

    fn clocks(&self, card: usize) -> Result<(u32, Vec<(usize, u32)>), HwError> {
        self.call(card, "NvAPI_GPU_GetAllClockFrequencies", |_| {
            Ok((3, vec![(0, 1_468_000), (4, 3_004_000)]))
        })
    }

    fn core_microvolts(&self, card: usize) -> Result<u64, HwError> {
        self.call(card, "NvAPI_GPU_GetVoltage", |_| Ok(850_000))
    }

    fn thermal_mask(&self, card: usize) -> Result<u32, HwError> {
        self.call(card, "NvAPI_GPU_ThermalGetSensors", |_| Ok(0b11))
    }

    fn thermal_sensors(&self, card: usize, _mask: u32) -> Result<Vec<i32>, HwError> {
        self.call(card, "NvAPI_GPU_ThermalGetSensors", |_| {
            Ok(vec![CORE_CELSIUS * 256, HOT_SPOT_CELSIUS * 256])
        })
    }

    fn bus(&self, card: usize) -> Result<u32, HwError> {
        self.call(card, "NvAPI_GPU_GetBusId", |state| {
            state.bus.ok_or(HwError::Refused {
                what: "NvAPI_GPU_GetBusId",
                status: STATUS_NOT_SUPPORTED,
            })
        })
    }
}

/// Several fake cards, as NVAPI would enumerate them: in the order given,
/// each answering for itself.
#[derive(Clone)]
pub(crate) struct FakeCards(Vec<FakeCard>);

impl FakeCards {
    /// These cards, in this order.
    pub(crate) fn of(cards: Vec<FakeCard>) -> Self {
        Self(cards)
    }

    fn card(&self, card: usize) -> Result<&FakeCard, HwError> {
        self.0
            .get(card)
            .ok_or_else(|| HwError::NotFound(format!("no card {card}")))
    }
}

impl Coolers for FakeCards {
    fn card_count(&self) -> usize {
        self.0.len()
    }

    fn card_name(&self, card: usize) -> Option<String> {
        self.0.get(card).and_then(|fake| fake.card_name(0))
    }

    fn identifiers(&self, card: usize) -> Result<(u32, u32), HwError> {
        self.card(card)?.identifiers(0)
    }

    fn fans(&self, card: usize) -> Result<Vec<Fan>, HwError> {
        self.card(card)?.fans(0)
    }

    fn set_level(&self, card: usize, cooler: usize, percent: i32) -> Result<(), HwError> {
        self.card(card)?.set_level(0, cooler, percent)
    }

    fn hand_back(&self, card: usize, cooler: usize, policy: u32) -> Result<(), HwError> {
        self.card(card)?.hand_back(0, cooler, policy)
    }

    fn enumerate_again(&self) -> Result<bool, HwError> {
        let mut same = true;
        for card in &self.0 {
            same &= card.enumerate_again()?;
        }
        Ok(same)
    }

    fn fan_coolers(&self, card: usize) -> Result<Vec<FanCooler>, HwError> {
        self.card(card)?.fan_coolers(0)
    }

    fn fan_control_table(&self, card: usize) -> Result<ControlTable, HwError> {
        self.card(card)?.fan_control_table(0)
    }

    fn set_fan_controls(&self, card: usize, table: &ControlTable) -> Result<(), HwError> {
        self.card(card)?.set_fan_controls(0, table)
    }
}

impl Cards for FakeCards {
    fn names(&self) -> Vec<String> {
        self.0.iter().flat_map(Cards::names).collect()
    }

    fn thermals(&self, card: usize) -> Result<Vec<Thermal>, HwError> {
        self.card(card)?.thermals(0)
    }

    fn tachometer(&self, card: usize) -> Result<Option<i32>, HwError> {
        self.card(card)?.tachometer(0)
    }

    fn memory(&self, card: usize) -> Result<Memory, HwError> {
        self.card(card)?.memory(0)
    }

    fn clocks(&self, card: usize) -> Result<(u32, Vec<(usize, u32)>), HwError> {
        self.card(card)?.clocks(0)
    }

    fn core_microvolts(&self, card: usize) -> Result<u64, HwError> {
        self.card(card)?.core_microvolts(0)
    }

    fn thermal_mask(&self, card: usize) -> Result<u32, HwError> {
        self.card(card)?.thermal_mask(0)
    }

    fn thermal_sensors(&self, card: usize, mask: u32) -> Result<Vec<i32>, HwError> {
        self.card(card)?.thermal_sensors(0, mask)
    }

    fn bus(&self, card: usize) -> Result<u32, HwError> {
        Cards::bus(self.card(card)?, 0)
    }
}

use hwcockpit_hw::gpu::amd::adl::{
    Activity, AdapterInfo, Adl, FanSpeedInfo, GcnInfo, LogAddress, LogSample, MemoryInfo,
    Od5Parameters, OdnPerformance, OdnTemperature, OverdriveCaps, PowerKind, SensorData, SpeedType,
    missing,
};

/// A made-up `atiadlxx.dll` with one AMD card in it (ADR-0118): there is no
/// AMD card on any machine this project is tested on, so the backend reads
/// this. Clones share one state, so a test keeps a handle on what it handed
/// to the backend.
#[derive(Clone, Default)]
pub(crate) struct FakeAdl(Arc<Mutex<AdlState>>);

/// What the made-up library answers.
#[derive(Default)]
struct AdlState {
    /// Exports it does not have.
    lacking: Vec<String>,
    /// Whether every call is refused, as a card that stopped answering.
    silent: bool,
    /// The card's Overdrive5 temperature, in millidegrees.
    od5_temperature: i32,
    /// Its fan, in rpm and in percent.
    rpm: i32,
    percent: i32,
    /// Its fan's range.
    fan: FanSpeedInfo,
    /// Its OverdriveN temperatures, by type.
    odn: Vec<(OdnTemperature, i32)>,
}

impl FakeAdl {
    /// A card at OverdriveN, level 7: an edge of 55.5 °C (55 by
    /// Overdrive5), a hot spot of 71, its fan at 1250 rpm and 33 %, its
    /// range 20 to 100 %, 1800 MHz, 180 W, 16 GiB.
    pub(crate) fn overdrive_n() -> Self {
        Self(Arc::new(Mutex::new(AdlState {
            od5_temperature: 55_000,
            rpm: 1250,
            percent: 33,
            fan: FanSpeedInfo {
                flags: 0,
                min_percent: 20,
                max_percent: 100,
                min_rpm: 0,
                max_rpm: 3300,
            },
            odn: vec![
                (OdnTemperature::Edge, 55_500),
                (OdnTemperature::HotSpot, 71),
            ],
            ..AdlState::default()
        })))
    }

    /// Takes an export out of the library.
    pub(crate) fn lacks(&self, export: &str) {
        self.state().lacking.push(export.to_owned());
    }

    /// Refuses every call from now on.
    pub(crate) fn go_silent(&self) {
        self.state().silent = true;
    }

    fn state(&self) -> std::sync::MutexGuard<'_, AdlState> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// One call: missing where the export is taken out, refused while
    /// silent or where `found` has nothing.
    fn answer<T>(
        &self,
        export: &str,
        found: impl FnOnce(&AdlState) -> Option<T>,
    ) -> Result<T, HwError> {
        let state = self.state();
        if state.lacking.iter().any(|lacking| lacking == export) {
            return Err(missing(export));
        }
        if state.silent {
            return Err(HwError::Refused {
                what: "a call",
                status: -1,
            });
        }
        found(&state).ok_or(HwError::Refused {
            what: "a call",
            status: -8,
        })
    }
}

impl Adl for FakeAdl {
    fn adapter_count(&self) -> Result<i32, HwError> {
        self.answer("ADL2_Adapter_NumberOfAdapters_Get", |_| Some(1))
    }

    fn adapter_infos(&self, _count: usize) -> Result<Vec<AdapterInfo>, HwError> {
        self.answer("ADL2_Adapter_AdapterInfo_Get", |_| {
            Some(vec![AdapterInfo {
                index: 0,
                udid: "PCI_VEN_1002&DEV_73BF&SUBSYS_0E3A1002&REV_C1_6&2B0B8C8F&0&00000019A"
                    .to_owned(),
                bus: 3,
                vendor: 0x1002,
                name: "AMD Radeon RX 6800".to_owned(),
                present: 1,
                exist: 1,
                pnp: "PCI\\VEN_1002&DEV_73BF&SUBSYS_0E3A1002&REV_C1\\6&2B0B8C8F&0&00000019"
                    .to_owned(),
                ..AdapterInfo::default()
            }])
        })
    }

    fn active(&self, _: i32) -> Result<bool, HwError> {
        self.answer("ADL2_Adapter_Active_Get", |_| Some(true))
    }

    fn gcn_info(&self, _: i32) -> Result<GcnInfo, HwError> {
        // Volcanic Islands: before the performance log.
        self.answer("ADL2_GcnAsicInfo_Get", |_| {
            Some(GcnInfo {
                family: 130,
                ..GcnInfo::default()
            })
        })
    }

    fn adapter_id(&self, _: i32) -> Result<i32, HwError> {
        self.answer("ADL2_Adapter_ID_Get", |_| Some(1))
    }

    fn log_device_create(&self, _: i32) -> Result<u32, HwError> {
        self.answer("ADL2_Device_PMLog_Device_Create", |_| None)
    }

    fn log_device_destroy(&self, _: u32) -> Result<(), HwError> {
        self.answer("ADL2_Device_PMLog_Device_Destroy", |_| Some(()))
    }

    fn log_support(&self, _: i32) -> Result<Vec<u16>, HwError> {
        self.answer("ADL2_Adapter_PMLog_Support_Get", |_| None)
    }

    fn log_start(&self, _: i32, _: &[u16], _: u32, _: u32) -> Result<LogAddress, HwError> {
        self.answer("ADL2_Adapter_PMLog_Start", |_| None)
    }

    fn log_stop(&self, _: i32, _: u32) -> Result<(), HwError> {
        self.answer("ADL2_Adapter_PMLog_Stop", |_| Some(()))
    }

    fn log_read(&self, _: LogAddress) -> Option<LogSample> {
        None
    }

    fn memory_info(&self, _: i32) -> Result<MemoryInfo, HwError> {
        self.answer("ADL2_Adapter_MemoryInfoX4_Get", |_| {
            Some(MemoryInfo {
                size: 16 << 30,
                ..MemoryInfo::default()
            })
        })
    }

    fn vram_usage_mb(&self, _: i32) -> Result<i32, HwError> {
        self.answer("ADL2_Adapter_DedicatedVRAMUsage_Get", |_| Some(2048))
    }

    fn overdrive_caps(&self, _: i32) -> Result<OverdriveCaps, HwError> {
        self.answer("ADL2_Overdrive_Caps", |_| {
            Some(OverdriveCaps {
                supported: 1,
                enabled: 1,
                version: 7,
            })
        })
    }

    fn od6_capabilities(&self, _: i32) -> Result<i32, HwError> {
        self.answer("ADL2_Overdrive6_Capabilities_Get", |_| Some(1))
    }

    fn od5_parameters(&self, _: i32) -> Result<Od5Parameters, HwError> {
        self.answer("ADL2_Overdrive5_ODParameters_Get", |_| None)
    }

    fn od5_temperature(&self, _: i32, _: i32) -> Result<i32, HwError> {
        self.answer("ADL2_Overdrive5_Temperature_Get", |state| {
            Some(state.od5_temperature)
        })
    }

    fn od5_fan_speed(&self, _: i32, _: i32, unit: SpeedType) -> Result<i32, HwError> {
        self.answer("ADL2_Overdrive5_FanSpeed_Get", |state| {
            Some(match unit {
                SpeedType::Rpm => state.rpm,
                SpeedType::Percent => state.percent,
            })
        })
    }

    fn od5_fan_speed_info(&self, _: i32, _: i32) -> Result<FanSpeedInfo, HwError> {
        self.answer("ADL2_Overdrive5_FanSpeedInfo_Get", |state| Some(state.fan))
    }

    fn od5_activity(&self, _: i32) -> Result<Activity, HwError> {
        self.answer("ADL2_Overdrive5_CurrentActivity_Get", |_| {
            Some(Activity {
                engine_clock: 180_000,
                memory_clock: 100_000,
                vddc: 1_100,
                activity_percent: 40,
                ..Activity::default()
            })
        })
    }

    fn od6_power(&self, _: i32, kind: PowerKind) -> Result<i32, HwError> {
        self.answer("ADL2_Overdrive6_CurrentPower_Get", |_| {
            (kind == PowerKind::Total).then_some(180 << 8)
        })
    }

    fn odn_temperature(&self, _: i32, kind: OdnTemperature) -> Result<i32, HwError> {
        self.answer("ADL2_OverdriveN_Temperature_Get", |state| {
            state
                .odn
                .iter()
                .find(|(which, _)| *which == kind)
                .map(|(_, value)| *value)
        })
    }

    fn odn_performance(&self, _: i32) -> Result<OdnPerformance, HwError> {
        self.answer("ADL2_OverdriveN_PerformanceStatus_Get", |_| None)
    }

    fn od8_log(&self, _: i32) -> Result<Vec<SensorData>, HwError> {
        self.answer("ADL2_New_QueryPMLogData_Get", |_| None)
    }
}

// What the tests of the graphics classes open them through: one place each,
// so that a change of how a graphics class is opened (ADR-0178) changes these
// and leaves what the tests assert as it is.

/// The cards of a made-up ADL, opened as the service opens AMD cards, at the
/// places `anchors` holds, with none of Windows' adapters to match them to.
pub(crate) fn amd_cards(
    fake: &FakeAdl,
    anchors: &crate::slots::Anchors,
) -> Option<crate::amd::AmdBackend> {
    let adl = fake.clone();
    crate::amd::AmdBackend::open_with(
        anchors,
        move || {
            hwcockpit_hw::gpu::amd::Amd::open_with(
                Box::new(adl),
                hwcockpit_hw::gpu::amd::Logs::Start,
            )
        },
        || Ok(Vec::new()),
    )
    .expect("a made-up library opens")
}

/// The coolers of fake NVIDIA cards, in this order, as the writable side is
/// given them: each card at the place its position gives it.
pub(crate) fn nvidia_coolers(cards: Vec<FakeCard>) -> crate::nvidia::NvidiaCoolers {
    crate::nvidia::NvidiaCoolers::of_cards(Arc::new(FakeCards::of(cards)), Duration::from_millis(5))
}

/// A machine without a mainboard chip, with these graphics.
pub(crate) fn graphics_devices(
    coolers: Option<crate::nvidia::NvidiaCoolers>,
    amd: Option<crate::amd::AmdBackend>,
) -> crate::startup::Devices {
    crate::startup::Devices::only(Vec::new())
        .with_coolers(coolers)
        .with_amd(amd)
}

/// What the service says about a machine without the driver and with these
/// graphics, each class's in the classes' order - the facts `system.info`
/// answers from.
fn facts_of(graphics: &[&dyn crate::graphics::Found]) -> crate::ipc::Facts {
    let driver = hwcockpit_hw::DriverStatus {
        install_location: None,
        installed_version: None,
        library_version: None,
        problem: Some("not installed".to_owned()),
        refusal: None,
        revocation_unchecked: false,
        too_new: false,
    };
    crate::startup::facts_about(&[], &driver, (None, graphics), None)
}

/// What the service says about a machine without the driver and with these
/// AMD cards - the facts `system.info` answers from.
pub(crate) fn graphics_facts(amd: Option<&crate::amd::AmdBackend>) -> crate::ipc::Facts {
    let found: Vec<&dyn crate::graphics::Found> = amd
        .iter()
        .map(|cards| *cards as &dyn crate::graphics::Found)
        .collect();
    facts_of(&found)
}

// What a graphics class found, handed to the start the way it hands it on:
// in the classes' order, a class that found nothing left out (ADR-0178).
impl crate::startup::Devices {
    /// With graphics in the processor - in a test, made-up adapters.
    pub(crate) fn with_graphics(self, graphics: Vec<crate::gpu::GpuBackend>) -> Self {
        self.with_found(
            (!graphics.is_empty()).then(|| Box::new(graphics) as Box<dyn crate::graphics::Found>),
        )
    }

    /// With NVIDIA cards - in a test, made-up cards.
    pub(crate) fn with_nvidia(self, nvidia: Option<crate::nvidia::NvidiaBackend>) -> Self {
        self.with_found(nvidia.map(|cards| Box::new(cards) as Box<dyn crate::graphics::Found>))
    }

    /// With AMD cards - in a test, read from a made-up library.
    pub(crate) fn with_amd(self, amd: Option<crate::amd::AmdBackend>) -> Self {
        self.with_found(amd.map(|cards| Box::new(cards) as Box<dyn crate::graphics::Found>))
    }
}

/// Made-up graphics in a processor (ADR-0024): there is no adapter to open
/// without D3DKMT, so the service's tests read this through
/// [`hwcockpit_hw::gpu::Graphics`]. Answers the same reading every time.
#[derive(Clone)]
pub(crate) struct FakeIntel {
    name: String,
    instance: String,
    engines: Vec<hwcockpit_hw::gpu::Engine>,
    power: Option<hwcockpit_hw::modules::ModuleSource>,
    telemetry: hwcockpit_hw::gpu::igcl::Supported,
    reading: hwcockpit_hw::gpu::Reading,
}

impl FakeIntel {
    /// An Arc graphics: two engines, shared memory only, its power read
    /// through the embedded module, and a clock and a temperature from
    /// Intel's library.
    pub(crate) fn arc() -> Self {
        let engine = |slug: &str, name: &str, node: u32| hwcockpit_hw::gpu::Engine {
            slug: slug.to_owned(),
            name: name.to_owned(),
            node,
        };
        Self {
            name: "Intel(R) Arc(TM) Graphics".to_owned(),
            instance: r"PCI\VEN_8086&DEV_7D55&SUBSYS_00000000&REV_08\3&0&0&10".to_owned(),
            engines: vec![engine("3d", "3D", 0), engine("copy", "Copy", 1)],
            power: Some(hwcockpit_hw::modules::ModuleSource::Embedded),
            telemetry: hwcockpit_hw::gpu::igcl::Supported {
                clock: true,
                temperature: true,
                voltage: false,
            },
            reading: hwcockpit_hw::gpu::Reading {
                engines: vec![Some(12.5), Some(0.0)],
                total: Some(12.5),
                shared_used: Some(1 << 28),
                shared_total: Some(8 << 30),
                dedicated_used: None,
                power_watts: Some(1.5),
                telemetry: hwcockpit_hw::gpu::igcl::Telemetry {
                    clock_mhz: Some(800.0),
                    temperature_celsius: Some(45.0),
                    voltage: None,
                },
            },
        }
    }

    /// The same adapter at another place on the bus: another device
    /// instance path, so another adapter to recognise.
    pub(crate) fn at(mut self, position: u8) -> Self {
        self.instance = format!(r"PCI\VEN_8086&DEV_7D55&SUBSYS_00000000&REV_08\3&0&0&{position}");
        self
    }
}

impl hwcockpit_hw::gpu::Graphics for FakeIntel {
    fn name(&self) -> &str {
        &self.name
    }

    fn fingerprint(&self) -> String {
        hwcockpit_hw::fingerprint::of(self.instance.as_bytes())
    }

    fn pci(&self) -> (Option<u16>, Option<u16>) {
        (Some(0x8086), Some(0x7D55))
    }

    fn engines(&self) -> &[hwcockpit_hw::gpu::Engine] {
        &self.engines
    }

    fn dedicated(&self) -> bool {
        false
    }

    fn power_source(&self) -> Option<&hwcockpit_hw::modules::ModuleSource> {
        self.power.as_ref()
    }

    fn telemetry(&self) -> hwcockpit_hw::gpu::igcl::Supported {
        self.telemetry
    }

    fn read(&mut self) -> Result<hwcockpit_hw::gpu::Reading, HwError> {
        Ok(self.reading.clone())
    }
}

/// Made-up Intel adapters, opened as the service opens the graphics in a
/// processor, at the places `anchors` holds.
pub(crate) fn intel_graphics(
    adapters: Vec<FakeIntel>,
    anchors: &crate::slots::Anchors,
) -> Vec<crate::gpu::GpuBackend> {
    crate::gpu::GpuBackend::placed(
        adapters
            .into_iter()
            .map(|adapter| Box::new(adapter) as Box<dyn hwcockpit_hw::gpu::Graphics>)
            .collect(),
        anchors,
    )
}

/// The device instance path of the fake NVIDIA card as Windows would name
/// it, at a place on the bus.
pub(crate) fn nvidia_instance(position: u8) -> String {
    format!(r"PCI\VEN_10DE&DEV_1D01&SUBSYS_85F41043&REV_A1\4&0&0&000{position}")
}

/// The same instance, with no bus number the kernel answered.
pub(crate) fn nvidia_unplaced(position: u8) -> hwcockpit_hw::gpu::d3dkmt::Located {
    hwcockpit_hw::gpu::d3dkmt::Located::unplaced(nvidia_instance(position))
}

/// The same instance, on a PCI bus as the kernel would answer it (ADR-0228).
pub(crate) fn nvidia_on_bus(position: u8, bus: u32) -> hwcockpit_hw::gpu::d3dkmt::Located {
    hwcockpit_hw::gpu::d3dkmt::Located {
        instance: nvidia_instance(position),
        bus: Some(bus),
    }
}

/// One of Windows' NVIDIA adapters, as the graphics kernel would describe
/// the fake card at a place on the bus: two engines, memory of its own.
/// Described only - reading it would ask the kernel.
pub(crate) fn nvidia_kernel_adapter(position: u8) -> hwcockpit_hw::gpu::Adapter {
    nvidia_kernel_adapter_stating(position, hwcockpit_hw::gpu::d3dkmt::Limits::default())
}

/// The same, its driver stating these limits through Windows (ADR-0215).
pub(crate) fn nvidia_kernel_adapter_stating(
    position: u8,
    limits: hwcockpit_hw::gpu::d3dkmt::Limits,
) -> hwcockpit_hw::gpu::Adapter {
    nvidia_kernel_adapter_with(position, limits, None)
}

/// The same, on a PCI bus as the kernel answers it (ADR-0228).
pub(crate) fn nvidia_kernel_adapter_on_bus(position: u8, bus: u32) -> hwcockpit_hw::gpu::Adapter {
    nvidia_kernel_adapter_with(
        position,
        hwcockpit_hw::gpu::d3dkmt::Limits::default(),
        Some(bus),
    )
}

fn nvidia_kernel_adapter_with(
    position: u8,
    limits: hwcockpit_hw::gpu::d3dkmt::Limits,
    bus: Option<u32>,
) -> hwcockpit_hw::gpu::Adapter {
    use hwcockpit_hw::gpu::d3dkmt::{Description, Engine, EngineKind};
    hwcockpit_hw::gpu::Adapter::new(Description {
        interface: format!(r"\\?\PCI#VEN_10DE&DEV_1D01#{position}"),
        instance: nvidia_instance(position),
        vendor_id: Some(0x10DE),
        device_id: Some(0x1D01),
        integrated: false,
        engines: vec![
            Engine {
                node: 0,
                kind: EngineKind::ThreeD,
            },
            Engine {
                node: 1,
                kind: EngineKind::Copy,
            },
        ],
        dedicated: true,
        limits,
        bus,
    })
}

/// Fake NVIDIA cards, opened as the service opens NVIDIA cards, at the
/// places `anchors` holds - with Windows naming these device instances and
/// listing these adapters of NVIDIA's.
pub(crate) fn nvidia_cards(
    cards: Vec<FakeCard>,
    instances: Vec<String>,
    kernel: Vec<hwcockpit_hw::gpu::Adapter>,
    anchors: &crate::slots::Anchors,
) -> Option<crate::nvidia::NvidiaBackend> {
    nvidia_cards_located(
        cards,
        instances
            .into_iter()
            .map(hwcockpit_hw::gpu::d3dkmt::Located::unplaced)
            .collect(),
        kernel,
        anchors,
    )
}

/// [`nvidia_cards`], with Windows naming each adapter's bus as well (ADR-0228).
pub(crate) fn nvidia_cards_located(
    cards: Vec<FakeCard>,
    instances: Vec<hwcockpit_hw::gpu::d3dkmt::Located>,
    kernel: Vec<hwcockpit_hw::gpu::Adapter>,
    anchors: &crate::slots::Anchors,
) -> Option<crate::nvidia::NvidiaBackend> {
    crate::nvidia::NvidiaBackend::open_with(
        anchors,
        move || {
            let cards: Arc<dyn Cards> = Arc::new(FakeCards::of(cards));
            Ok(Some(cards))
        },
        move || instances,
        move || Ok(kernel),
    )
    .expect("fake cards open")
}

/// Every graphics class at once, as the start opens them.
#[derive(Default)]
pub(crate) struct Graphics {
    pub(crate) intel: Vec<crate::gpu::GpuBackend>,
    pub(crate) nvidia: Option<crate::nvidia::NvidiaBackend>,
    pub(crate) amd: Option<crate::amd::AmdBackend>,
}

impl Graphics {
    /// What the service says about a machine without the driver and with
    /// these graphics - the facts `system.info` answers from.
    pub(crate) fn facts(&self) -> crate::ipc::Facts {
        use crate::graphics::Found;
        let found: Vec<&dyn Found> = (!self.intel.is_empty())
            .then_some(&self.intel as &dyn Found)
            .into_iter()
            .chain(self.nvidia.as_ref().map(|cards| cards as &dyn Found))
            .chain(self.amd.as_ref().map(|cards| cards as &dyn Found))
            .collect();
        facts_of(&found)
    }

    /// A machine without a mainboard chip, with these graphics.
    pub(crate) fn devices(self) -> crate::startup::Devices {
        crate::startup::Devices::only(Vec::new())
            .with_graphics(self.intel)
            .with_nvidia(self.nvidia)
            .with_amd(self.amd)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One reading of the cooler in a dump.
    struct Reported {
        level: i32,
        policy: i32,
        lowest: i32,
        highest: i32,
    }

    /// The steps of a dump: each label - a line that is not indented and
    /// ends in a colon - with the reading under it.
    fn steps_of(dump: &str) -> Vec<(String, Reported)> {
        let mut steps = Vec::new();
        let mut label: Option<String> = None;
        for line in dump.lines() {
            if !line.starts_with(' ') && line.ends_with(':') {
                label = Some(line.trim_end_matches(':').to_owned());
            } else if let Some(reading) = line.trim().strip_prefix("level ") {
                let words: Vec<&str> = reading
                    .split([' ', ',', '%'])
                    .filter(|word| !word.is_empty())
                    .collect();
                let after = |name: &str| {
                    let at = words.iter().position(|word| *word == name).unwrap();
                    words[at + 1]
                };
                let (lowest, highest) = after("range").split_once("..").unwrap();
                steps.push((
                    label.take().expect("a reading under a label"),
                    Reported {
                        level: words[0].parse().unwrap(),
                        policy: after("policy").parse().unwrap(),
                        lowest: lowest.parse().unwrap(),
                        highest: highest.parse().unwrap(),
                    },
                ));
            }
        }
        steps
    }

    /// The measurement of 2026-10-19, replayed step by step against the
    /// fake card: the same level and the same policy after every step.
    ///
    /// The steps are read from the dump itself, so that the fake and the
    /// measurement cannot drift apart unseen: each label says what was done,
    /// the line under it what the card then reported.
    #[test]
    fn the_fake_card_answers_as_the_gt_1030_was_measured() {
        let dump = include_str!(
            "../../../docs/03-hardware/register-dumps/nvapi-cooler-gt1030-2026-10-19.txt"
        );
        let steps = steps_of(dump);
        assert_eq!(steps.len(), 7, "seven steps in the dump");

        let card = FakeCard::new();
        let (first, found) = &steps[0];
        assert_eq!(first, "1 as found");
        let fan = card.fans(0).unwrap()[0];
        assert_eq!((fan.level_percent, fan.policy), (found.level, found.policy));
        assert_eq!((fan.lowest, fan.highest), (found.lowest, found.highest));

        for (label, reported) in &steps[1..] {
            let (_, action) = label.split_once(' ').unwrap();
            if let Some(rest) = action.strip_prefix("set ") {
                let amount: i32 = rest.split_whitespace().next().unwrap().parse().unwrap();
                let level = if rest.contains("below the lowest") {
                    found.lowest - amount
                } else {
                    amount
                };
                card.set_level(0, 0, level).unwrap();
            } else if action == "handed back, policy as found" {
                card.hand_back(0, 0, u32::try_from(found.policy).unwrap())
                    .unwrap();
            } else if action == "handed back, policy auto (32)" {
                card.hand_back(0, 0, POLICY_AUTO).unwrap();
            } else {
                panic!("a step this test does not know: {label}");
            }
            let fan = card.fans(0).unwrap()[0];
            assert_eq!(
                (fan.level_percent, fan.policy),
                (reported.level, reported.policy),
                "after step {label}"
            );
        }
    }

    /// The second measurement of that day: a card left at "manual" goes
    /// back to its own automatic when handed back with "auto".
    #[test]
    fn auto_brings_a_card_left_at_manual_back() {
        let dump = include_str!(
            "../../../docs/03-hardware/register-dumps/nvapi-cooler-gt1030-auto-2026-10-19.txt"
        );
        let steps = steps_of(dump);
        assert_eq!(steps.len(), 2, "before and after");
        let (before, after) = (&steps[0].1, &steps[1].1);

        let card = FakeCard::new();
        card.foreign(before.level, before.policy);
        card.hand_back(0, 0, POLICY_AUTO).unwrap();
        assert_eq!(card.state(), (after.level, after.policy));
    }

    /// A call into a card that hangs stays inside until it is let go, and
    /// the card can be looked at meanwhile.
    #[test]
    fn a_held_card_keeps_its_caller_until_released() {
        let card = FakeCard::new();
        card.hold();
        let caller = {
            let card = card.clone();
            std::thread::spawn(move || card.set_level(0, 0, 60))
        };
        assert!(waited_for(|| card.inside()), "the call went in");
        assert!(!caller.is_finished(), "and has not come back");
        assert_eq!(card.state(), (OWN_LEVEL, POLICY_OWN), "nothing set yet");

        card.release();
        caller.join().unwrap().unwrap();
        assert!(!card.inside());
        assert_eq!(card.state(), (60, 1));
    }

    /// A refused setting call changes nothing and says -8; it is still
    /// listed as asked, and the card still reads.
    #[test]
    fn a_refusing_card_says_minus_eight() {
        let card = FakeCard::new();
        card.refuse(true);
        let said = card.set_level(0, 0, 60).unwrap_err().to_string();
        assert!(said.contains("status -8"), "{said}");
        assert!(card.hand_back(0, 0, POLICY_AUTO).is_err());
        assert_eq!(card.state(), (OWN_LEVEL, POLICY_OWN));
        assert!(card.fans(0).is_ok(), "reads still answer");
        assert_eq!(
            card.calls(),
            vec![CardCall::SetLevel(60), CardCall::HandBack(POLICY_AUTO)]
        );

        card.refuse(false);
        card.set_level(0, 0, 60).unwrap();
        assert_eq!(card.state(), (60, 1));
    }

    /// Another program's write is what the card reports from then on.
    #[test]
    fn another_program_s_write_is_reported() {
        let card = FakeCard::new();
        card.set_level(0, 0, 60).unwrap();
        card.foreign(85, 1);
        let fan = card.fans(0).unwrap()[0];
        assert_eq!((fan.level_percent, fan.policy), (85, 1));
    }

    /// A card that stays at "manual" after "auto": what checking the policy
    /// as found after a hand-back is there to catch (ADR-0176).
    #[test]
    fn a_card_may_stay_manual_after_auto() {
        let card = FakeCard::new();
        card.stay_manual_after_auto(true);
        card.set_level(0, 0, 60).unwrap();
        card.hand_back(0, 0, POLICY_AUTO).unwrap();
        assert_eq!(card.state(), (LOWEST, 1));

        card.stay_manual_after_auto(false);
        card.hand_back(0, 0, POLICY_AUTO).unwrap();
        assert_eq!(card.state(), (OWN_LEVEL, POLICY_OWN));
    }

    /// After a driver reset every call through the handle is refused with
    /// -8 until the cards are enumerated again; then the card answers, with
    /// its own automatic.
    #[test]
    fn a_reset_card_answers_after_it_is_enumerated_again() {
        let card = FakeCard::new();
        card.set_level(0, 0, 60).unwrap();
        card.reset();
        for refused in [
            card.fans(0).map(|_| ()),
            card.set_level(0, 0, 60),
            card.hand_back(0, 0, POLICY_AUTO),
            card.identifiers(0).map(|_| ()),
        ] {
            let said = refused.unwrap_err().to_string();
            assert!(said.contains("status -8"), "{said}");
        }

        assert!(card.enumerate_again().unwrap());
        assert_eq!(card.calls().last(), Some(&CardCall::EnumerateAgain));
        let fan = card.fans(0).unwrap()[0];
        assert_eq!((fan.level_percent, fan.policy), (OWN_LEVEL, POLICY_OWN));
        assert_eq!(card.identifiers(0).unwrap(), CARD_IDENTIFIERS);
    }

    /// One card with one cooler, named as the test machine's.
    #[test]
    fn the_fake_card_is_one_card_with_one_cooler() {
        let card = FakeCard::new();
        assert_eq!(card.card_count(), 1);
        assert_eq!(card.card_name(0).as_deref(), Some(CARD_NAME));
        assert_eq!(card.card_name(1), None);
        assert!(card.fans(1).is_err(), "there is one card");
        assert!(card.set_level(0, 1, 60).is_err(), "and one cooler");
        card.set_level(0, 0, 150).unwrap();
        assert_eq!(card.state(), (HIGHEST, 1), "not above its highest");
    }

    /// The fake is a `Coolers` that may be handed to a writer's thread.
    #[test]
    fn the_fake_card_is_a_card_to_a_writer() {
        let card: Arc<dyn Coolers> = Arc::new(FakeCard::new());
        let writer = Arc::clone(&card);
        std::thread::spawn(move || writer.set_level(0, 0, 45))
            .join()
            .unwrap()
            .unwrap();
        assert_eq!(card.fans(0).unwrap()[0].level_percent, 45);
    }
}
