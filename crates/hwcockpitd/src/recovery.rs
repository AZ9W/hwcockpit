// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! `--restore-only`: put the hardware back, and do nothing else.
//!
//! Two callers, both of which need this to work when the ordinary service does
//! not (`docs/02-architecture/security-model.md`, 2.2):
//!
//! - the service control manager, as the recovery action after repeated failed
//!   starts, and
//! - an installer, before it removes the service.
//!
//! # What it deliberately does not do
//!
//! Regulate, enumerate for its own sake, watch anything, listen for power
//! events, take a control over, or add a simulated backend when no real one is
//! there. A recovery run that offered a mock control would report a success it
//! did not have.
//!
//! It shares exactly two things with the failing service: the state file and
//! the backends. Everything the normal start does around those - the control
//! loop, the watchdog, the lock, the power notifications - is precisely what
//! may have been failing, so none of it runs here.
//!
//! # Which controls, and how it knows
//!
//! From the file, never from the hardware. The registers of a chip that is
//! still in manual mode say nothing about who put it there or what it held
//! before. `state\restore.json` does, which is why this mode exists at all:
//! without that file a recovery run would have nothing to go on.
//!
//! # A control that will not go back
//!
//! Runs at full, as at the clean stop (ADR-0078; ADR-0200): this
//! is the last resort, nothing after it asks again, and the duty the dead
//! run left may be nought. It used to be only logged
//! and left at that duty. The run still ends incomplete,
//! with the state file kept and naming its original, so an installer still
//! refuses to remove the service, and the next start hands it back. Not for
//! a hand-back asked for and not yet confirmed, nor for a control nothing
//! is saved for ([`Driver::full_where_not_handed_back`]).

use crate::eventlog::{Event, report};
use hwcockpit_engine::Backends;
use tracing::{error, info, warn};

use crate::restore::{Driver, Start, Store};

/// What a recovery run found, and what it managed to do about it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Recovered {
    /// No saved state. Nothing was outstanding.
    NothingToDo,
    /// A file from an earlier boot, set aside (ADR-0058).
    ///
    /// Not a failure: the firmware set those registers again when the machine
    /// started, so there is nothing of the service's left in them.
    Stale {
        /// The boot the file belonged to.
        boot_id: u64,
        /// Where the file was moved to, for whoever wants to read it.
        kept: Option<String>,
    },
    /// A file from an earlier boot, left where it is because this run may
    /// not write to the data directory (ADR-0222).
    ///
    /// Not a failure, for the same reason as [`Recovered::Stale`]: it names
    /// nothing the firmware has not set again since.
    LeftStale {
        /// The boot the file belonged to.
        boot_id: u64,
    },
    /// A damaged file last written before this boot began (ADR-0239): set
    /// aside, or left where it is in a store that may not write.
    ///
    /// Not a failure either: no run of this boot wrote it, and the restart
    /// gave whatever it named back to the firmware.
    DamagedStale {
        /// What is wrong with it.
        problem: String,
        /// Where it was moved to; `None` when it was left where it is, or
        /// was gone by then.
        kept: Option<String>,
    },
    /// Everything the file named is back with its hardware.
    HandedBack {
        /// How many controls were put back.
        controls: usize,
    },
    /// Some controls could not be put back.
    Incomplete {
        /// How many the file named.
        controls: usize,
        /// How many refused.
        failed: usize,
    },
    /// The file could not be read, so nothing could be put back.
    Unreadable(String),
    /// The file could not be believed or read, in a data directory that is
    /// not the service's own (ADR-0222): nothing was put back, and
    /// what stands in the way is the folder, which only an administrator can
    /// clear.
    Unvouched(String),
}

impl Recovered {
    /// The exit code this outcome ends the process with.
    pub(crate) fn exit_code(&self) -> i32 {
        match self {
            Self::NothingToDo
            | Self::Stale { .. }
            | Self::LeftStale { .. }
            | Self::DamagedStale { .. }
            | Self::HandedBack { .. } => crate::exit::OK,
            Self::Incomplete { .. } | Self::Unreadable(_) => crate::exit::RESTORE_INCOMPLETE,
            Self::Unvouched(_) => crate::exit::DATA_DIRECTORY_UNSAFE,
        }
    }

    /// Writes what happened, in the words an installer's log will carry.
    ///
    /// A rescue is a warning: a run ended with controls still taken over,
    /// which went wrong and was survived - and it has to reach the file at
    /// the default level, because as the service's recovery action this run
    /// has no console anybody reads. Nothing to do is only information.
    pub(crate) fn report(&self) {
        match self {
            Self::NothingToDo => info!("nothing was left taken over - nothing to hand back"),
            Self::Stale { boot_id, kept } => info!(
                boot_id = *boot_id,
                kept = kept.as_deref().unwrap_or("-"),
                "the saved state is from an earlier boot - the firmware has set those registers since, and the file was set aside"
            ),
            Self::LeftStale { boot_id } => info!(
                boot_id = *boot_id,
                "the saved state is from an earlier boot - the firmware has set those registers since, and the file stays where it is, as this run may not write there"
            ),
            Self::DamagedStale { problem, kept } => warn!(
                problem = problem.as_str(),
                kept = kept.as_deref().unwrap_or("-"),
                "the saved state is damaged and was last written before this boot began - the firmware has set those registers since, and nothing was handed back"
            ),
            Self::HandedBack { controls } => {
                report!(
                    Event::RestoreRescued,
                    controls = *controls,
                    "a run had left controls taken over - every one of them is back with its hardware"
                );
            }
            Self::Incomplete { controls, failed } => report!(
                Event::RestoreIncomplete,
                controls = *controls,
                failed = *failed,
                "some controls could not be handed back - they are still being driven, \
                 at full where that could be written, and the service must not be \
                 removed while that is true"
            ),
            Self::Unreadable(problem) => report!(
                Event::RestoreIncomplete,
                problem = problem.as_str(),
                "the saved state could not be read - nothing was handed back"
            ),
            Self::Unvouched(problem) => report!(
                Event::RestoreIncomplete,
                problem = problem.as_str(),
                "the saved state could not be believed, in a data directory that is not the                  service's own - nothing was handed back; remove what is in the way of the                  data directory, restart and try again"
            ),
        }
    }
}

/// Hands back everything the state file names.
///
/// Takes the store and the backends rather than making them, so that a test
/// can hand it a simulator and a directory of its own.
pub(crate) fn hand_everything_back(store: Store, backends: &mut Backends) -> Recovered {
    hand_everything_back_within(store, backends, BUDGET)
}

/// [`hand_everything_back`], with the hand-back done by `budget` from now -
/// [`BUDGET`] but in a test that waits for a card that does not answer.
///
/// A graphics card's cooler is handed back by its writer's thread and
/// confirmed by the card (ADR-0175, ADR-0176): the hand-back waits for the
/// confirmation until the budget is spent and no longer, so a call into the
/// driver that does not come back makes the run incomplete, never endless.
pub(crate) fn hand_everything_back_within(
    store: Store,
    backends: &mut Backends,
    budget: std::time::Duration,
) -> Recovered {
    let deadline = || std::time::Instant::now() + budget;
    // Asked before the store goes to the driver: a file nobody can vouch for
    // in a data directory that is not the service's own is the folder's
    // fault, and says so (ADR-0222).
    let reading = !store.writable();
    let (mut driver, start) = Driver::start(store, backends);

    match start {
        Start::Fresh => Recovered::NothingToDo,
        Start::SetAside { boot_id, kept } => Recovered::Stale { boot_id, kept },
        Start::LeftStale { boot_id } => Recovered::LeftStale { boot_id },
        Start::DamagedSetAside { problem, kept } => Recovered::DamagedStale { problem, kept },
        Start::LeftDamaged { problem } => Recovered::DamagedStale {
            problem,
            kept: None,
        },
        // A file in folders that are not the service's is nobody's to vouch
        // for either (ADR-0260): nothing handed back from it, and the
        // code that names the folder, as ADR-0222 has it.
        Start::LeftUnvouched => Recovered::Unvouched(crate::restore::UNVOUCHED_LEFT.to_owned()),
        Start::Blocked(problem) if reading => Recovered::Unvouched(problem),
        Start::Blocked(problem) => Recovered::Unreadable(problem),
        Start::Adopted { controls, refused } => {
            for (control, problem) in &refused {
                error!(
                    control = control.as_str(),
                    problem = problem.as_str(),
                    "no backend would take this saved state"
                );
            }

            if refused.is_empty() {
                return hand_back_and_clear(&mut driver, backends, &controls, deadline());
            }

            // At least one entry belongs to nobody here. Hand back what can be
            // handed back, and keep the file: it is the only record of the
            // ones that could not be, and a file that is slightly
            // over-complete is the safe direction to be wrong in. The entries
            // put back now are simply put back again next time, with the same
            // bytes.
            let failed = backends.restore_all_until(&controls, deadline());
            for (control, error) in &failed {
                error!(control = control.as_str(), problem = %error, "could not hand back");
            }
            // What refused runs at full. A write brings the file in
            // line before the duty, as every write does: what went back now
            // leaves it, and the entries nobody took and the originals of
            // what refused stay, with their bytes.
            driver.full_where_not_handed_back(backends, &failed, OCCASION);
            Recovered::Incomplete {
                controls: controls.len() + refused.len(),
                failed: refused.len() + failed.len(),
            }
        }
    }
}

/// How long the hand-back waits, in all, for a bus another program holds
/// (ADR-0083).
///
/// This is the last resort - the service has failed to start three times, and
/// nothing after this run asks again - so it waits rather than gives up after
/// one attempt. As long as the clean stop does, for the same reason.
const BUDGET: std::time::Duration = std::time::Duration::from_secs(3);

/// What the event of a control left at full names as its occasion.
const OCCASION: &str = "in the recovery run";

/// Hands every adopted control back and removes the file.
///
/// Only when nothing was refused: with the file gone, an entry nobody took
/// would have no record left anywhere. A control that refused stays in the
/// file and runs at full (ADR-0078).
fn hand_back_and_clear(
    driver: &mut Driver,
    backends: &mut Backends,
    controls: &[hwcockpit_engine::model::ControlId],
    deadline: std::time::Instant,
) -> Recovered {
    let (failed, leftover) = driver.finish(backends, controls, deadline);
    for (control, error) in &failed {
        error!(control = control.as_str(), problem = %error, "could not hand back");
    }
    if let Some(error) = leftover {
        // The hardware is back but the file is still there. It will be adopted
        // again on the next run, which puts the same bytes back a second time
        // - harmless, and better than a file deleted on a guess.
        warn!(problem = %error, "the saved state could not be removed afterwards");
    }
    driver.full_where_not_handed_back(backends, &failed, OCCASION);

    if failed.is_empty() {
        Recovered::HandedBack {
            controls: controls.len(),
        }
    } else {
        Recovered::Incomplete {
            controls: controls.len(),
            failed: failed.len(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::restore::Loaded;
    use crate::testing::{Scratch, SharedMock};
    use hwcockpit_engine::Readings;
    use hwcockpit_engine::backend::BackendError;
    use hwcockpit_engine::backend::mock::MockBackend;
    use hwcockpit_engine::model::{Duty, SensorValue};

    const BOOT: u64 = 1_700_000_000;

    /// A rescue reaches the file at the default level: a run had left fans
    /// taken over, which went wrong and was survived, and as the recovery
    /// action this run has no console. A run with nothing to do stays out.
    #[test]
    fn a_rescue_reaches_the_log_file_and_nothing_to_do_does_not() {
        let scratch = Scratch::new();
        let (_logging, subscriber) = crate::logging::to_file(scratch.path());

        tracing::subscriber::with_default(subscriber, || {
            Recovered::HandedBack { controls: 2 }.report();
            Recovered::NothingToDo.report();
        });

        let file = std::fs::read_dir(scratch.path())
            .expect("readable")
            .filter_map(|entry| entry.ok().map(|entry| entry.path()))
            .find(|path| path.extension().is_some_and(|extension| extension == "log"))
            .expect("a log file");
        let text = std::fs::read_to_string(file).expect("readable");
        assert!(text.contains("every one of them is back"), "{text}");
        assert!(text.contains("controls=2"), "{text}");
        assert!(!text.contains("nothing to hand back"), "{text}");
    }

    /// A backend set holding the simulator.
    fn simulator() -> Backends {
        simulator_seen().0
    }

    /// [`simulator`], and the simulator behind it, for a test to refuse
    /// with and look at.
    fn simulator_seen() -> (Backends, SharedMock) {
        let mock = SharedMock::new();
        let mut backends = Backends::new();
        backends
            .add(Box::new(mock.clone()))
            .expect("the simulator is the only backend here");
        (backends, mock)
    }

    /// What the simulated fan is doing.
    fn rpm(backends: &mut Backends) -> f64 {
        let mut readings = Readings::new();
        let _ = backends.read(&mut readings);
        readings
            .get(&MockBackend::tachometer_id())
            .and_then(SensorValue::as_valid)
            .unwrap_or(0.0)
    }

    /// Leaves a control taken over, the way a service that died would.
    fn leave_a_control_driven(scratch: &Scratch) {
        let mut backends = simulator();
        let (mut driver, _) = Driver::start(Store::at(scratch.store_path(), BOOT), &mut backends);
        driver
            .write(&mut backends, &MockBackend::control_id(), Duty::new(50.0))
            .expect("write");
    }

    #[test]
    fn a_control_left_driven_is_put_back() {
        // The case the mode exists for: the service died with a fan in manual
        // mode and cannot be started again.
        let scratch = Scratch::new();
        leave_a_control_driven(&scratch);

        let mut backends = simulator();
        let outcome = hand_everything_back(Store::at(scratch.store_path(), BOOT), &mut backends);

        assert_eq!(outcome, Recovered::HandedBack { controls: 1 });
        assert_eq!(outcome.exit_code(), crate::exit::OK);
        assert!(
            (rpm(&mut backends) - 1800.0).abs() < 1.0,
            "the board drives its fan again, at {}",
            rpm(&mut backends)
        );
    }

    #[test]
    fn the_file_is_gone_afterwards() {
        // Unlike a suspend or a stall, this is the end of the claim: there is
        // no service left to take anything over again.
        let scratch = Scratch::new();
        leave_a_control_driven(&scratch);

        let mut backends = simulator();
        hand_everything_back(Store::at(scratch.store_path(), BOOT), &mut backends);

        let store = Store::at(scratch.store_path(), BOOT);
        assert_eq!(store.load().expect("load"), Loaded::Nothing);
    }

    #[test]
    fn nothing_outstanding_is_a_success() {
        // An installer runs this whether or not anything was driven. Reporting
        // a failure for the ordinary case would have it refuse to uninstall.
        let scratch = Scratch::new();
        let mut backends = simulator();

        let outcome = hand_everything_back(Store::at(scratch.store_path(), BOOT), &mut backends);
        assert_eq!(outcome, Recovered::NothingToDo);
        assert_eq!(outcome.exit_code(), crate::exit::OK);
    }

    #[test]
    fn a_file_from_an_earlier_boot_is_not_a_failure() {
        // The firmware set those registers again when the machine started.
        let scratch = Scratch::new();
        leave_a_control_driven(&scratch);

        let mut backends = simulator();
        let outcome = hand_everything_back(
            Store::at(scratch.store_path(), BOOT + 86_400),
            &mut backends,
        );

        let Recovered::Stale {
            boot_id: BOOT,
            kept: Some(kept),
        } = &outcome
        else {
            panic!("{outcome:?}");
        };
        // Set aside, not deleted (ADR-0058): this path is the only thing that
        // can still say how the hardware stood before the run that ended badly.
        assert!(std::path::Path::new(kept).exists(), "{kept}");
        assert!(!scratch.store_path().exists());
        assert_eq!(outcome.exit_code(), crate::exit::OK);
    }

    /// A damaged file last written before this boot began is no failure of
    /// the hand-back either: set aside, exit code 0 (ADR-0239). One of this
    /// boot still is (ADR-0223).
    #[test]
    fn a_damaged_file_from_before_the_boot_is_not_a_failure() {
        let scratch = Scratch::new();
        leave_a_control_driven(&scratch);
        std::fs::write(scratch.store_path(), b"{ not json").expect("damage it");
        let written = std::fs::metadata(scratch.store_path())
            .and_then(|metadata| metadata.modified())
            .expect("a write time");
        let hour = std::time::Duration::from_secs(3600);

        let mut backends = simulator();
        let outcome = hand_everything_back(
            Store::at(scratch.store_path(), BOOT).started_at(Some(written - hour)),
            &mut backends,
        );
        assert!(matches!(outcome, Recovered::Unreadable(_)), "{outcome:?}");
        assert_eq!(outcome.exit_code(), crate::exit::RESTORE_INCOMPLETE);

        let outcome = hand_everything_back(
            Store::at(scratch.store_path(), BOOT).started_at(Some(written + hour)),
            &mut backends,
        );
        let Recovered::DamagedStale {
            kept: Some(kept), ..
        } = &outcome
        else {
            panic!("{outcome:?}");
        };
        assert!(std::path::Path::new(kept).exists(), "{kept}");
        assert!(!scratch.store_path().exists());
        assert_eq!(outcome.exit_code(), crate::exit::OK);
    }

    #[test]
    fn a_control_that_cannot_be_put_back_is_reported_as_a_failure() {
        // The one an installer has to act on: removing the service now would
        // leave that fan in manual mode with nothing able to undo it.
        let scratch = Scratch::new();
        let store = Store::at(scratch.store_path(), BOOT);
        store
            .save(&[(
                MockBackend::control_id(),
                hwcockpit_engine::backend::OriginalState {
                    kind: "from-a-build-that-saved-something-else".to_owned(),
                    bytes: vec![(0, 100)],
                },
            )])
            .expect("save");

        let mut backends = simulator();
        let outcome = hand_everything_back(Store::at(scratch.store_path(), BOOT), &mut backends);

        assert_eq!(
            outcome,
            Recovered::Incomplete {
                controls: 1,
                failed: 1
            }
        );
        assert_eq!(outcome.exit_code(), crate::exit::RESTORE_INCOMPLETE);
        assert!(
            scratch.store_path().exists(),
            "the entry nobody took must keep its record"
        );
    }

    /// ADR-0078 in the last resort: a
    /// control whose hand-back is refused runs at full, not at the duty the
    /// run that died left it at. The run still ends incomplete, so an
    /// installer still refuses, and the file still names the control with
    /// its original, byte for byte, for the next start to hand back.
    #[test]
    fn a_control_that_will_not_go_back_is_left_at_full() {
        let scratch = Scratch::new();
        leave_a_control_driven(&scratch);
        let before = std::fs::read(scratch.store_path()).expect("the file");

        let (mut backends, mock) = simulator_seen();
        mock.with(|mock| mock.refuse_restores = usize::MAX);
        let outcome = hand_everything_back(Store::at(scratch.store_path(), BOOT), &mut backends);

        assert_eq!(
            outcome,
            Recovered::Incomplete {
                controls: 1,
                failed: 1
            }
        );
        assert_eq!(outcome.exit_code(), crate::exit::RESTORE_INCOMPLETE);
        assert_eq!(
            mock.with(|mock| mock.last_written(&MockBackend::control_id())),
            Some(Duty::FULL)
        );
        assert_eq!(
            std::fs::read(scratch.store_path()).expect("still there"),
            before,
            "the original, as it was saved"
        );
    }

    /// The same beside an entry no backend here takes, where the file is
    /// kept whatever goes back: the control that refused runs at full, and
    /// the file keeps both entries with their bytes.
    #[test]
    fn a_control_that_will_not_go_back_beside_one_nobody_took_is_left_at_full() {
        let scratch = Scratch::new();
        beside_an_entry_nobody_takes(&scratch);
        let before = std::fs::read(scratch.store_path()).expect("the file");

        let (mut backends, mock) = simulator_seen();
        mock.with(|mock| mock.refuse_restores = usize::MAX);
        let outcome = hand_everything_back(Store::at(scratch.store_path(), BOOT), &mut backends);

        assert_eq!(
            outcome,
            Recovered::Incomplete {
                controls: 2,
                failed: 2
            }
        );
        assert_eq!(outcome.exit_code(), crate::exit::RESTORE_INCOMPLETE);
        assert_eq!(
            mock.with(|mock| mock.last_written(&MockBackend::control_id())),
            Some(Duty::FULL)
        );
        assert_eq!(
            std::fs::read(scratch.store_path()).expect("still there"),
            before,
            "both entries, as they were saved"
        );
    }

    /// A control that goes back is with its board afterwards, never driven to
    /// full on the way out.
    #[test]
    fn a_control_that_goes_back_is_not_run_at_full() {
        let scratch = Scratch::new();
        leave_a_control_driven(&scratch);

        let (mut backends, mock) = simulator_seen();
        let outcome = hand_everything_back(Store::at(scratch.store_path(), BOOT), &mut backends);

        assert_eq!(outcome, Recovered::HandedBack { controls: 1 });
        assert_eq!(mock.with(|mock| mock.restore_calls), 1);
        assert_eq!(
            mock.with(|mock| mock.last_written(&MockBackend::control_id())),
            None
        );
    }

    /// The same beside an entry nobody takes: only what refused would run
    /// at full, and the file is left as it was.
    #[test]
    fn a_control_that_goes_back_beside_one_nobody_took_is_not_run_at_full() {
        let scratch = Scratch::new();
        beside_an_entry_nobody_takes(&scratch);
        let before = std::fs::read(scratch.store_path()).expect("the file");

        let (mut backends, mock) = simulator_seen();
        let outcome = hand_everything_back(Store::at(scratch.store_path(), BOOT), &mut backends);

        assert_eq!(
            outcome,
            Recovered::Incomplete {
                controls: 2,
                failed: 1
            }
        );
        assert_eq!(mock.with(|mock| mock.restore_calls), 1);
        assert_eq!(
            mock.with(|mock| mock.last_written(&MockBackend::control_id())),
            None
        );
        assert_eq!(
            std::fs::read(scratch.store_path()).expect("still there"),
            before
        );
    }

    /// Leaves the simulated control driven, and beside it in the file a
    /// state no backend here takes - a USB device that is not plugged in.
    fn beside_an_entry_nobody_takes(scratch: &Scratch) {
        leave_a_control_driven(scratch);
        let store = Store::at(scratch.store_path(), BOOT);
        let Loaded::Saved(mut states) = store.load().expect("load") else {
            panic!("the control left driven is in the file");
        };
        states.push((
            hwcockpit_engine::model::ControlId::new("usb/absent/0/fan/0").expect("an id"),
            hwcockpit_engine::backend::OriginalState {
                kind: "usb-absent".to_owned(),
                bytes: vec![(0, 40)],
            },
        ));
        store.save(&states).expect("save");
    }

    #[test]
    fn an_unreadable_file_is_a_failure_and_is_kept() {
        // It is the only record of what was taken over. Deleting it because it
        // could not be parsed would destroy the evidence and the way back.
        let scratch = Scratch::new();
        leave_a_control_driven(&scratch);
        std::fs::write(scratch.store_path(), b"{ not json").expect("damage it");

        let mut backends = simulator();
        let outcome = hand_everything_back(Store::at(scratch.store_path(), BOOT), &mut backends);

        assert!(matches!(outcome, Recovered::Unreadable(_)), "{outcome:?}");
        assert_eq!(outcome.exit_code(), crate::exit::RESTORE_INCOMPLETE);
        assert!(scratch.store_path().exists(), "the file must be kept");
    }

    /// In a data directory that is not the service's own (ADR-0222, point
    /// 1): a file from an earlier boot names nothing to hand back and stays
    /// where it is - a success, so an uninstallation goes on; a file that
    /// cannot be read stops it with the code that names the folder, and is
    /// kept as well.
    #[test]
    fn a_store_that_only_reads_passes_an_old_file_and_stops_at_one_it_cannot_read() {
        let scratch = Scratch::new();
        leave_a_control_driven(&scratch);
        let before = std::fs::read(scratch.store_path()).expect("the file");

        let mut backends = simulator();
        let outcome = hand_everything_back(
            Store::at(scratch.store_path(), BOOT + 86_400).only_reading(),
            &mut backends,
        );
        assert_eq!(outcome, Recovered::LeftStale { boot_id: BOOT });
        assert_eq!(outcome.exit_code(), crate::exit::OK);
        assert_eq!(
            std::fs::read(scratch.store_path()).expect("still there"),
            before,
            "nothing moved, nothing written"
        );

        std::fs::write(scratch.store_path(), b"{ not json").expect("damage it");
        let mut backends = simulator();
        let outcome = hand_everything_back(
            Store::at(scratch.store_path(), BOOT).only_reading(),
            &mut backends,
        );
        assert!(matches!(outcome, Recovered::Unvouched(_)), "{outcome:?}");
        assert_eq!(outcome.exit_code(), crate::exit::DATA_DIRECTORY_UNSAFE);
        assert!(scratch.store_path().exists(), "the file must be kept");
    }

    /// ADR-0260: beside folders that are not the service's,
    /// a saved state of this boot whose owner check would pass is not handed
    /// back - nothing is adopted from it - and the run ends with the code
    /// that names the folder, the file left as it was; none there is nothing
    /// to do.
    #[test]
    fn a_saved_state_in_folders_not_the_service_s_is_not_handed_back() {
        let scratch = Scratch::new();
        let mut backends = simulator();
        let outcome = hand_everything_back(
            Store::at(scratch.store_path(), BOOT).unbelieved(),
            &mut backends,
        );
        assert_eq!(outcome, Recovered::NothingToDo);

        leave_a_control_driven(&scratch);
        let before = std::fs::read(scratch.store_path()).expect("the file");
        let mut backends = simulator();
        let outcome = hand_everything_back(
            Store::at(scratch.store_path(), BOOT).unbelieved(),
            &mut backends,
        );
        assert_eq!(
            outcome,
            Recovered::Unvouched(crate::restore::UNVOUCHED_LEFT.to_owned())
        );
        assert_eq!(outcome.exit_code(), crate::exit::DATA_DIRECTORY_UNSAFE);
        assert_eq!(
            std::fs::read(scratch.store_path()).expect("still there"),
            before,
            "nothing moved, nothing written"
        );
    }

    /// The state a run found the fake card's cooler in, in the file, and
    /// the cooler left at "manual", 60 - what a run that crashed leaves.
    fn leave_a_cooler_driven(scratch: &Scratch, card: &crate::testing::FakeCard) {
        use hwcockpit_hw::gpu::nvapi::Coolers as _;
        let (device, subsystem) = card.identifiers(0).expect("the fake answers");
        let state = crate::nvidia::Saved {
            policy: crate::testing::POLICY_OWN,
            level: 30,
            cooler: 0,
            subsystem,
            device,
            id: None,
        }
        .state();
        Store::at(scratch.store_path(), BOOT)
            .save(&[(
                hwcockpit_engine::model::ControlId::new("gpu/nvidia/0/cooler/0").expect("an id"),
                state,
            )])
            .expect("save");
        card.foreign(60, 1);
    }

    /// The cards' coolers by themselves, as `--restore-only` opens them.
    fn cards_alone(card: &crate::testing::FakeCard) -> Backends {
        let mut backends = Backends::new();
        backends
            .add(Box::new(crate::nvidia::NvidiaCoolers::alone(
                std::sync::Arc::new(card.clone()),
                std::time::Duration::from_millis(5),
            )))
            .expect("the cards are the only backend here");
        backends
    }

    /// A card's cooler left at "manual" by a run that crashed is handed
    /// back with "auto", the card reports its own 16 again, and the file is
    /// gone (ADR-0175, ADR-0176).
    #[test]
    fn a_cooler_left_driven_is_put_back() {
        let scratch = Scratch::new();
        let card = crate::testing::FakeCard::new();
        leave_a_cooler_driven(&scratch, &card);

        let mut backends = cards_alone(&card);
        let outcome = hand_everything_back(Store::at(scratch.store_path(), BOOT), &mut backends);

        assert_eq!(outcome, Recovered::HandedBack { controls: 1 });
        assert_eq!(outcome.exit_code(), crate::exit::OK);
        assert_eq!(card.state(), (30, crate::testing::POLICY_OWN));
        assert_eq!(
            card.calls(),
            vec![crate::testing::CardCall::HandBack(
                hwcockpit_hw::gpu::nvapi::POLICY_AUTO
            )]
        );
        assert!(!scratch.store_path().exists());
    }

    /// A card whose driver does not answer: the run ends within its budget,
    /// incomplete, with the exit code that says so, and the file kept.
    #[test]
    fn a_hung_card_makes_the_run_incomplete_and_not_endless() {
        let scratch = Scratch::new();
        let card = crate::testing::FakeCard::new();
        leave_a_cooler_driven(&scratch, &card);
        let mut backends = cards_alone(&card);
        card.hold();

        let budget = std::time::Duration::from_millis(200);
        let began = std::time::Instant::now();
        let outcome = hand_everything_back_within(
            Store::at(scratch.store_path(), BOOT),
            &mut backends,
            budget,
        );
        let took = began.elapsed();

        assert_eq!(
            outcome,
            Recovered::Incomplete {
                controls: 1,
                failed: 1
            }
        );
        assert_eq!(outcome.exit_code(), crate::exit::RESTORE_INCOMPLETE);
        assert!(
            took < budget + std::time::Duration::from_secs(1),
            "{took:?}"
        );
        assert!(scratch.store_path().exists(), "the record is kept");
        assert_eq!(card.state(), (60, 1));
        card.release();
    }

    /// A hand-back asked for and not yet confirmed when the budget is spent
    /// ([`BackendError::Pending`], a card's or a USB device's writer giving
    /// it back) is not overridden with full (ADR-0200);
    /// any other refusal runs the same control at full.
    #[test]
    fn only_a_hand_back_that_is_not_on_its_way_is_overridden_with_full() {
        let scratch = Scratch::new();
        leave_a_control_driven(&scratch);
        let control = MockBackend::control_id();
        let (mut backends, mock) = simulator_seen();
        let (mut driver, start) =
            Driver::start(Store::at(scratch.store_path(), BOOT), &mut backends);
        assert!(matches!(start, Start::Adopted { .. }), "{start:?}");

        let pending = BackendError::Pending("the writer is giving it back".to_owned());
        driver.full_where_not_handed_back(&mut backends, &[(control.clone(), pending)], OCCASION);
        assert_eq!(mock.with(|mock| mock.last_written(&control)), None);

        let busy = BackendError::Busy("the bus is held by another program".to_owned());
        driver.full_where_not_handed_back(&mut backends, &[(control.clone(), busy)], OCCASION);
        assert_eq!(
            mock.with(|mock| mock.last_written(&control)),
            Some(Duty::FULL)
        );
    }

    /// NVAPI that does not answer while it is opened: the run goes on
    /// without the cards, and says nothing came back.
    #[test]
    fn a_driver_that_does_not_open_holds_nothing_up() {
        let card = crate::testing::FakeCard::new();
        card.hold();
        let held = card.clone();
        let began = std::time::Instant::now();
        let opened = crate::nvidia::NvidiaCoolers::alone_within(
            std::time::Duration::from_millis(100),
            std::time::Duration::from_millis(5),
            move || {
                let card: std::sync::Arc<dyn hwcockpit_hw::gpu::nvapi::Coolers> =
                    std::sync::Arc::new(held);
                Some(card)
            },
        );
        assert!(opened.is_none());
        assert!(began.elapsed() < std::time::Duration::from_secs(1));
        card.release();
    }

    #[test]
    fn running_it_twice_is_harmless() {
        // An installer may well do exactly that, and so may an administrator
        // who is not sure whether the first one worked.
        let scratch = Scratch::new();
        leave_a_control_driven(&scratch);

        let mut backends = simulator();
        hand_everything_back(Store::at(scratch.store_path(), BOOT), &mut backends);
        let again = hand_everything_back(Store::at(scratch.store_path(), BOOT), &mut backends);

        assert_eq!(again, Recovered::NothingToDo);
        assert_eq!(again.exit_code(), crate::exit::OK);
    }
}
