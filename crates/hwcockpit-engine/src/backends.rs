// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Several backends, addressed as one.
//!
//! A machine can have a mainboard chip and an external controller at the same
//! time, and the control loop must not care. This holds the backends, merges
//! what they offer and routes a write to the one that owns the control.
//!
//! # Why this is not itself a `Backend`
//!
//! [`SensorSource::id`](crate::backend::SensorSource::id) promises a single stable prefix that all of a backend's
//! identifiers begin with. A set of backends has no such prefix, and inventing
//! one would make the promise false. So this is its own type, and the trait
//! keeps meaning what it says.
//!
//! # One failing backend does not stop the others
//!
//! If a device is unplugged mid-run, its reads start failing. Its sensors then
//! report as [`SensorStatus::Unavailable`](crate::model::SensorStatus::Unavailable) and everything else carries on -
//! because the alternative, letting one absent controller stall the loop that
//! governs every fan in the machine, is the more dangerous failure.

use crate::backend::{Backend, BackendError, Inventory, OriginalState, Readings};
use crate::model::{ControlId, Duty, SensorId, SensorValue};

/// Why a backend could not be added.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum CompositionError {
    /// Two backends claim identifiers that cannot be told apart.
    ///
    /// Routing a write means finding the backend whose prefix an identifier
    /// starts with. If one prefix is a prefix of another, that lookup is
    /// ambiguous and a write could land on the wrong device.
    #[error("backend `{new}` overlaps with `{existing}`")]
    OverlappingPrefix {
        /// Prefix of the backend being added.
        new: String,
        /// Prefix that is already present.
        existing: String,
    },
    /// A backend offered an identifier outside its own prefix.
    ///
    /// Routing relies on the prefix, so an identifier that does not carry it
    /// could never be routed back to its owner.
    #[error("backend `{prefix}` offers `{id}`, which is outside its own prefix")]
    StrayIdentifier {
        /// Prefix the backend promised.
        prefix: String,
        /// Identifier it offered instead.
        id: String,
    },
}

/// One backend and what is known about it.
struct Entry {
    backend: Box<dyn Backend>,
    prefix: String,
    /// Sensors from the last enumeration, so they can be marked unavailable
    /// when this backend stops answering.
    sensors: Vec<SensorId>,
    /// What it offered when it was last asked, or `None` when it did not
    /// answer - kept so that one backend can be asked again without asking
    /// the others.
    offered: Option<Inventory>,
}

/// A set of backends, addressed as one.
#[derive(Default)]
pub struct Backends {
    entries: Vec<Entry>,
}

impl std::fmt::Debug for Backends {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("Backends")
            .field("prefixes", &self.prefixes())
            .finish_non_exhaustive()
    }
}

/// Whether an identifier belongs below a prefix.
///
/// Compares whole segments. `lpc/nct6791d` must not swallow
/// `lpc/nct6791d-second`, which a plain `starts_with` would do.
pub(crate) fn belongs_to(prefix: &str, id: &str) -> bool {
    id == prefix
        || (id.len() > prefix.len()
            && id.starts_with(prefix)
            && id.as_bytes().get(prefix.len()) == Some(&b'/'))
}

/// Whether two prefixes could claim the same identifier.
pub(crate) fn prefixes_collide(left: &str, right: &str) -> bool {
    belongs_to(left, right) || belongs_to(right, left)
}

impl Backends {
    /// An empty set.
    pub fn new() -> Self {
        Self::default()
    }

    /// Adds a backend.
    ///
    /// Rejects a prefix that could be confused with one already present, so
    /// that routing stays unambiguous for the life of the set.
    ///
    /// # Errors
    ///
    /// [`CompositionError::OverlappingPrefix`] for such a prefix.
    pub fn add(&mut self, backend: Box<dyn Backend>) -> Result<(), CompositionError> {
        let prefix = backend.id().to_owned();
        if let Some(existing) = self
            .entries
            .iter()
            .find(|entry| prefixes_collide(&entry.prefix, &prefix))
        {
            return Err(CompositionError::OverlappingPrefix {
                new: prefix,
                existing: existing.prefix.clone(),
            });
        }

        self.entries.push(Entry {
            backend,
            prefix,
            sensors: Vec::new(),
            offered: None,
        });
        Ok(())
    }

    /// How many backends are present.
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// Whether no backend is present.
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// The prefixes currently held, in the order they were added.
    pub fn prefixes(&self) -> Vec<&str> {
        self.entries
            .iter()
            .map(|entry| entry.prefix.as_str())
            .collect()
    }

    /// Asks every backend what it offers and merges the answers.
    ///
    /// A backend that fails contributes nothing and its reason is returned
    /// alongside the inventory: the caller logs it, and the machine keeps
    /// running on whatever else answered. This is also how a device that
    /// appeared since the last call is picked up, so the service calls it at
    /// start and after resume.
    pub fn enumerate(&mut self) -> (Inventory, Vec<(String, BackendError)>) {
        let mut problems = Vec::new();
        for entry in &mut self.entries {
            ask(entry, &mut problems);
        }
        (self.offered(), problems)
    }

    /// The prefixes of the backends that did not answer when they were last
    /// asked, in the order they were added.
    pub fn unanswered(&self) -> Vec<String> {
        self.entries
            .iter()
            .filter(|entry| entry.offered.is_none())
            .map(|entry| entry.prefix.clone())
            .collect()
    }

    /// Asks again only the backends that did not answer last time, and
    /// merges what every backend has offered, in the order they were added.
    ///
    /// For a chip that was busy when the machine woke, or when the service
    /// started: asking it again is a probe on its bus, and asking the
    /// others with it would be one on theirs for nothing. Returns how many
    /// answered this time besides.
    pub fn enumerate_unanswered(&mut self) -> (Inventory, Vec<(String, BackendError)>, usize) {
        let mut problems = Vec::new();
        let mut answered = 0;
        for entry in self
            .entries
            .iter_mut()
            .filter(|entry| entry.offered.is_none())
        {
            ask(entry, &mut problems);
            if entry.offered.is_some() {
                answered += 1;
            }
        }
        (self.offered(), problems, answered)
    }

    /// What every backend offered when it was last asked, in the order they
    /// were added - the order the interface draws and the history keeps.
    fn offered(&self) -> Inventory {
        let mut inventory = Inventory::default();
        for offered in self
            .entries
            .iter()
            .filter_map(|entry| entry.offered.as_ref())
        {
            inventory.sensors.extend(offered.sensors.iter().cloned());
            inventory.controls.extend(offered.controls.iter().cloned());
        }
        inventory
    }

    /// Reads every backend into one set of readings.
    ///
    /// The sensors of a backend that fails are stored as unavailable rather
    /// than left out: a value that silently stops arriving looks to the engine
    /// like a value that stopped changing.
    pub fn read(&mut self, out: &mut Readings) -> Vec<(String, BackendError)> {
        let mut problems = Vec::new();

        for entry in &mut self.entries {
            if let Err(error) = entry.backend.read(out) {
                for id in &entry.sensors {
                    out.set(id.clone(), SensorValue::unavailable());
                }
                problems.push((entry.prefix.clone(), error));
            }
        }

        problems
    }

    /// Applies a duty through whichever backend owns the control.
    ///
    /// # Errors
    ///
    /// [`BackendError::Unknown`] when no backend owns it, otherwise what that
    /// backend's [`Backend::write`] reports.
    pub fn write(&mut self, control: &ControlId, duty: Duty) -> Result<(), BackendError> {
        self.owner(control)?.write(control, duty)
    }

    /// Applies several duties, each through the backend that owns its
    /// control, and every backend's at once ([`Backend::write_many`],
    /// ADR-0199). Each answer in the order given; [`BackendError::Unknown`]
    /// for a control no backend owns.
    pub fn write_all(&mut self, writes: &[(ControlId, Duty)]) -> Vec<Result<(), BackendError>> {
        let groups = self.grouped(writes.iter().map(|(control, _)| control));
        let mut answers: Vec<Option<Result<(), BackendError>>> = vec![None; writes.len()];
        // `grouped` hands out the entries and the places it found, so every
        // look-up below finds what it looks for; a place left empty would be
        // answered as a control nobody owns.
        for (entry, places) in groups {
            let mine: Vec<(ControlId, Duty)> = places
                .iter()
                .filter_map(|&at| writes.get(at).cloned())
                .collect();
            let Some(found) = self.entries.get_mut(entry) else {
                continue;
            };
            let said = found.backend.write_many(&mine);
            for (at, answer) in places.into_iter().zip(said) {
                if let Some(slot) = answers.get_mut(at) {
                    *slot = Some(answer);
                }
            }
        }
        answered(answers, writes.iter().map(|(control, _)| control))
    }

    /// Hands a control back to its hardware.
    ///
    /// # Errors
    ///
    /// [`BackendError::Unknown`] when no backend owns it, otherwise what that
    /// backend's [`Backend::restore`] reports.
    pub fn restore(&mut self, control: &ControlId) -> Result<(), BackendError> {
        self.owner(control)?.restore(control)
    }

    /// Hands every control back, and reports everything that went wrong.
    ///
    /// Deliberately does not stop at the first failure. This runs on the way
    /// out and after a fault, and one device refusing must not leave the rest
    /// of the machine in manual mode
    /// (`docs/02-architecture/security-model.md`).
    pub fn restore_all(&mut self, controls: &[ControlId]) -> Vec<(ControlId, BackendError)> {
        self.restore_grouped(controls, None)
    }

    /// Hands every control back, each trying until the one `deadline`, and
    /// reports everything that went wrong (see [`Backend::restore_until`]).
    ///
    /// One deadline for all rather than one each: what the caller has is a
    /// time to be done by, and a second control must not get less of it
    /// because the first one took long - nor more than there is.
    pub fn restore_all_until(
        &mut self,
        controls: &[ControlId],
        deadline: std::time::Instant,
    ) -> Vec<(ControlId, BackendError)> {
        self.restore_grouped(controls, Some(deadline))
    }

    /// Hands every control back through its backend, every backend's at
    /// once ([`Backend::restore_many`], ADR-0199), and reports what went
    /// wrong in the order given.
    fn restore_grouped(
        &mut self,
        controls: &[ControlId],
        deadline: Option<std::time::Instant>,
    ) -> Vec<(ControlId, BackendError)> {
        let groups = self.grouped(controls.iter());
        let mut answers: Vec<Option<Result<(), BackendError>>> = vec![None; controls.len()];
        // As in `write_all`: every look-up finds what `grouped` found.
        for (entry, places) in groups {
            let mine: Vec<ControlId> = places
                .iter()
                .filter_map(|&at| controls.get(at).cloned())
                .collect();
            let Some(found) = self.entries.get_mut(entry) else {
                continue;
            };
            let said = found.backend.restore_many(&mine, deadline);
            for (at, answer) in places.into_iter().zip(said) {
                if let Some(slot) = answers.get_mut(at) {
                    *slot = Some(answer);
                }
            }
        }
        answered(answers, controls.iter())
            .into_iter()
            .zip(controls)
            .filter_map(|(answer, control)| answer.err().map(|error| (control.clone(), error)))
            .collect()
    }

    /// The controls by the backend that owns them: each backend's entry
    /// with the places of its controls, in the order given. A control no
    /// backend owns is in no group.
    fn grouped<'a>(
        &self,
        controls: impl Iterator<Item = &'a ControlId>,
    ) -> Vec<(usize, Vec<usize>)> {
        let mut groups: Vec<(usize, Vec<usize>)> = Vec::new();
        for (at, control) in controls.enumerate() {
            let Some(entry) = self
                .entries
                .iter()
                .position(|entry| belongs_to(&entry.prefix, control.as_str()))
            else {
                continue;
            };
            match groups.iter_mut().find(|(owner, _)| *owner == entry) {
                Some((_, places)) => places.push(at),
                None => groups.push((entry, vec![at])),
            }
        }
        groups
    }

    /// Saves the original state of a control, without writing.
    ///
    /// The step before the first write: see [`Backend::prepare`].
    ///
    /// # Errors
    ///
    /// [`BackendError::Unknown`] when no backend owns it, otherwise what that
    /// backend's [`Backend::prepare`] reports.
    pub fn prepare(&mut self, control: &ControlId) -> Result<(), BackendError> {
        self.owner(control)?.prepare(control)
    }

    /// Every control a backend has found written by something else.
    ///
    /// Drained from each backend in turn: see [`Backend::displaced`]. Asked for
    /// after a write, because that is when a backend can have noticed - the
    /// comparison happens under the same lock as the write it is about to make
    /// and nowhere else.
    pub fn displaced(&mut self) -> Vec<ControlId> {
        self.entries
            .iter_mut()
            .flat_map(|entry| entry.backend.displaced())
            .collect()
    }

    /// Has every backend look at its taken-over outputs again.
    ///
    /// What a wake needs: see [`Backend::recapture`]. Returns the controls
    /// whose saved state was replaced, across all of them.
    pub fn recapture(&mut self) -> Vec<ControlId> {
        self.entries
            .iter_mut()
            .flat_map(|entry| entry.backend.recapture())
            .collect()
    }

    /// Whether a control holds again what `state` saved: see
    /// [`Backend::as_found`].
    ///
    /// # Errors
    ///
    /// [`BackendError::Unknown`] when no backend owns it, otherwise what that
    /// backend's [`Backend::as_found`] reports.
    pub fn as_found(
        &mut self,
        control: &ControlId,
        state: &OriginalState,
    ) -> Result<bool, BackendError> {
        self.owner(control)?.as_found(control, state)
    }

    /// Collects the original state every backend has saved.
    ///
    /// The service persists the result. Nothing is filtered: a backend that
    /// saved something has written something, and that is precisely what has
    /// to survive a restart.
    pub fn saved_states(&self) -> Vec<(ControlId, OriginalState)> {
        self.entries
            .iter()
            .flat_map(|entry| entry.backend.saved_states())
            .collect()
    }

    /// Hands a persisted state back to the backend the control belongs to.
    ///
    /// Routed by prefix like every other call, so a state cannot be applied to
    /// a device it did not come from.
    ///
    /// # Errors
    ///
    /// [`BackendError::Unknown`] when no backend owns it, otherwise what that
    /// backend's [`Backend::adopt`] reports.
    pub fn adopt(
        &mut self,
        control: &ControlId,
        state: &OriginalState,
    ) -> Result<(), BackendError> {
        self.owner(control)?.adopt(control, state)
    }

    /// Finds the backend a control belongs to.
    fn owner(&mut self, control: &ControlId) -> Result<&mut Box<dyn Backend>, BackendError> {
        self.entries
            .iter_mut()
            .find(|entry| belongs_to(&entry.prefix, control.as_str()))
            .map(|entry| &mut entry.backend)
            .ok_or_else(|| BackendError::Unknown(control.as_str().to_owned()))
    }
}

/// The answers of a grouped call, a control no backend owns - or one its
/// backend gave no answer for - refused as unknown.
fn answered<'a>(
    answers: Vec<Option<Result<(), BackendError>>>,
    controls: impl Iterator<Item = &'a ControlId>,
) -> Vec<Result<(), BackendError>> {
    answers
        .into_iter()
        .zip(controls)
        .map(|(answer, control)| {
            answer.unwrap_or_else(|| Err(BackendError::Unknown(control.as_str().to_owned())))
        })
        .collect()
}

/// Asks one backend what it offers, and records the answer on its entry.
fn ask(entry: &mut Entry, problems: &mut Vec<(String, BackendError)>) {
    match entry.backend.enumerate() {
        Ok(offered) => {
            // A backend that offers identifiers outside its own prefix
            // could never be routed to. Drop those rather than carry a
            // control that no write could ever reach.
            let prefix = entry.prefix.clone();
            let (sensors, strays): (Vec<_>, Vec<_>) = offered
                .sensors
                .into_iter()
                .partition(|sensor| belongs_to(&prefix, sensor.id.as_str()));
            let (controls, control_strays): (Vec<_>, Vec<_>) = offered
                .controls
                .into_iter()
                .partition(|control| belongs_to(&prefix, control.id.as_str()));

            for stray in strays {
                problems.push((
                    prefix.clone(),
                    BackendError::Unknown(
                        CompositionError::StrayIdentifier {
                            prefix: prefix.clone(),
                            id: stray.id.as_str().to_owned(),
                        }
                        .to_string(),
                    ),
                ));
            }
            for stray in control_strays {
                problems.push((
                    prefix.clone(),
                    BackendError::Unknown(
                        CompositionError::StrayIdentifier {
                            prefix: prefix.clone(),
                            id: stray.id.as_str().to_owned(),
                        }
                        .to_string(),
                    ),
                ));
            }

            entry.sensors = sensors.iter().map(|sensor| sensor.id.clone()).collect();
            entry.offered = Some(Inventory { sensors, controls });
        }
        Err(error) => {
            entry.sensors.clear();
            entry.offered = None;
            problems.push((entry.prefix.clone(), error));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::backend::mock::MockBackend;
    use crate::backend::{ControlDescriptor, SensorDescriptor, SensorSource};
    use crate::model::{SensorKind, SensorStatus};

    /// A backend that answers with whatever it was told to.
    struct Stub {
        prefix: &'static str,
        sensors: Vec<&'static str>,
        fail_enumerate: bool,
        fail_read: bool,
    }

    impl Stub {
        fn new(prefix: &'static str, sensors: Vec<&'static str>) -> Self {
            Self {
                prefix,
                sensors,
                fail_enumerate: false,
                fail_read: false,
            }
        }
    }

    impl SensorSource for Stub {
        fn id(&self) -> &str {
            self.prefix
        }

        fn enumerate(&mut self) -> Result<Inventory, BackendError> {
            if self.fail_enumerate {
                return Err(BackendError::Access("device gone".to_owned()));
            }
            Ok(Inventory {
                sensors: self
                    .sensors
                    .iter()
                    .map(|id| SensorDescriptor {
                        wiring: None,
                        id: SensorId::new(*id).expect("id"),
                        kind: SensorKind::Temperature,
                        name: (*id).to_owned(),
                    })
                    .collect(),
                controls: Vec::<ControlDescriptor>::new(),
            })
        }

        fn read(&mut self, out: &mut Readings) -> Result<(), BackendError> {
            if self.fail_read {
                return Err(BackendError::Access("device gone".to_owned()));
            }
            for id in &self.sensors {
                out.set(SensorId::new(*id).expect("id"), SensorValue::valid(42.0));
            }
            Ok(())
        }
    }

    impl Backend for Stub {
        fn write(&mut self, _control: &ControlId, _duty: Duty) -> Result<(), BackendError> {
            Ok(())
        }

        fn restore(&mut self, _control: &ControlId) -> Result<(), BackendError> {
            Ok(())
        }
    }

    /// A backend that refuses as many enumerations as it is told to, and
    /// counts every time it is asked.
    struct Late {
        prefix: &'static str,
        refusals: u32,
        asked: std::sync::Arc<std::sync::atomic::AtomicU32>,
    }

    impl SensorSource for Late {
        fn id(&self) -> &str {
            self.prefix
        }

        fn enumerate(&mut self) -> Result<Inventory, BackendError> {
            self.asked
                .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            if self.refusals > 0 {
                self.refusals -= 1;
                return Err(BackendError::Access("bus busy".to_owned()));
            }
            Ok(Inventory {
                sensors: vec![SensorDescriptor {
                    wiring: None,
                    id: SensorId::new(format!("{}/temp/0", self.prefix)).expect("id"),
                    kind: SensorKind::Temperature,
                    name: "late".to_owned(),
                }],
                controls: Vec::new(),
            })
        }

        fn read(&mut self, _out: &mut Readings) -> Result<(), BackendError> {
            Ok(())
        }
    }

    impl Backend for Late {
        fn write(&mut self, _control: &ControlId, _duty: Duty) -> Result<(), BackendError> {
            Ok(())
        }

        fn restore(&mut self, _control: &ControlId) -> Result<(), BackendError> {
            Ok(())
        }
    }

    /// A chip busy when it was first asked is asked again on its own, and
    /// what it offers then takes the place it would have had. The
    /// one that answered is not asked a second time.
    #[test]
    fn a_backend_that_did_not_answer_is_asked_again_alone() {
        use std::sync::Arc;
        use std::sync::atomic::{AtomicU32, Ordering};

        let busy = Arc::new(AtomicU32::new(0));
        let healthy = Arc::new(AtomicU32::new(0));
        let mut backends = Backends::new();
        backends
            .add(Box::new(Late {
                prefix: "lpc/nct6791d",
                refusals: 1,
                asked: Arc::clone(&busy),
            }))
            .expect("first");
        backends
            .add(Box::new(Late {
                prefix: "usb/aquaero",
                refusals: 0,
                asked: Arc::clone(&healthy),
            }))
            .expect("second");

        let (first, problems) = backends.enumerate();
        assert_eq!(problems.len(), 1);
        assert_eq!(first.sensors.len(), 1);
        assert_eq!(backends.unanswered(), vec!["lpc/nct6791d".to_owned()]);

        let (again, problems, answered) = backends.enumerate_unanswered();
        assert!(problems.is_empty(), "{problems:?}");
        assert_eq!(answered, 1);
        assert_eq!(backends.unanswered(), [] as [String; 0]);
        let order: Vec<&str> = again
            .sensors
            .iter()
            .map(|sensor| sensor.id.as_str())
            .collect();
        assert_eq!(order, vec!["lpc/nct6791d/temp/0", "usb/aquaero/temp/0"]);
        assert_eq!(busy.load(Ordering::Relaxed), 2);
        assert_eq!(healthy.load(Ordering::Relaxed), 1, "asked once only");

        // Nothing left to ask: nobody is asked.
        let (_, _, answered) = backends.enumerate_unanswered();
        assert_eq!(answered, 0);
        assert_eq!(healthy.load(Ordering::Relaxed), 1);
    }

    #[test]
    fn two_backends_appear_as_one_inventory() {
        let mut backends = Backends::new();
        backends
            .add(Box::new(Stub::new(
                "lpc/nct6791d",
                vec!["lpc/nct6791d/temp/0"],
            )))
            .expect("first");
        backends
            .add(Box::new(Stub::new(
                "usb/aquaero",
                vec!["usb/aquaero/temp/0"],
            )))
            .expect("second");

        let (inventory, problems) = backends.enumerate();
        assert!(problems.is_empty(), "{problems:?}");
        assert_eq!(inventory.sensors.len(), 2);
        assert_eq!(backends.prefixes(), vec!["lpc/nct6791d", "usb/aquaero"]);
    }

    #[test]
    fn a_prefix_that_could_be_confused_is_refused() {
        // `lpc/nct6791d` would swallow `lpc/nct6791d/extra`, and a write meant
        // for one could land on the other.
        let mut backends = Backends::new();
        backends
            .add(Box::new(Stub::new("lpc/nct6791d", vec![])))
            .expect("first");
        let result = backends.add(Box::new(Stub::new("lpc/nct6791d/extra", vec![])));
        assert!(matches!(
            result,
            Err(CompositionError::OverlappingPrefix { .. })
        ));
    }

    #[test]
    fn a_similar_but_distinct_prefix_is_accepted() {
        // The check compares whole segments: these two never collide.
        let mut backends = Backends::new();
        backends
            .add(Box::new(Stub::new("lpc/nct6791d", vec![])))
            .expect("first");
        backends
            .add(Box::new(Stub::new("lpc/nct6791d-second", vec![])))
            .expect("second");
        assert_eq!(backends.len(), 2);
    }

    #[test]
    fn a_failing_backend_does_not_take_the_others_with_it() {
        let mut backends = Backends::new();
        let mut broken = Stub::new("usb/aquaero", vec!["usb/aquaero/temp/0"]);
        broken.fail_read = true;
        backends.add(Box::new(broken)).expect("first");
        backends
            .add(Box::new(Stub::new(
                "lpc/nct6791d",
                vec!["lpc/nct6791d/temp/0"],
            )))
            .expect("second");

        let (_, problems) = backends.enumerate();
        assert!(problems.is_empty(), "{problems:?}");

        let mut readings = Readings::new();
        let problems = backends.read(&mut readings);
        assert_eq!(problems.len(), 1, "exactly the broken one");

        let working = SensorId::new("lpc/nct6791d/temp/0").expect("id");
        assert_eq!(
            readings.get(&working).and_then(SensorValue::as_valid),
            Some(42.0)
        );
    }

    #[test]
    fn the_sensors_of_a_vanished_device_become_unavailable() {
        // The failure this guards against: a controller is unplugged, its last
        // reading stays on screen, and a curve keeps regulating on a number
        // that stopped being true minutes ago.
        let mut backends = Backends::new();
        backends
            .add(Box::new(Stub::new(
                "usb/aquaero",
                vec!["usb/aquaero/temp/0"],
            )))
            .expect("added");
        backends.enumerate();

        let mut readings = Readings::new();
        backends.read(&mut readings);
        let id = SensorId::new("usb/aquaero/temp/0").expect("id");
        assert_eq!(
            readings.get(&id).map(|value| value.status),
            Some(SensorStatus::Valid)
        );

        // Now the device goes away.
        let mut gone = Stub::new("usb/aquaero", vec!["usb/aquaero/temp/0"]);
        gone.fail_read = true;
        let mut backends = Backends::new();
        backends.add(Box::new(gone)).expect("added");
        backends.enumerate();
        let mut readings = Readings::new();
        backends.read(&mut readings);
        assert_eq!(
            readings.get(&id).map(|value| value.status),
            Some(SensorStatus::Unavailable),
            "a sensor that stopped answering has to say so"
        );
    }

    #[test]
    fn an_identifier_outside_its_own_prefix_is_dropped() {
        // It could never be routed back to its owner, so offering it would
        // promise a control that no write could ever reach.
        let mut backends = Backends::new();
        backends
            .add(Box::new(Stub::new(
                "usb/aquaero",
                vec!["usb/aquaero/temp/0", "lpc/nct6791d/temp/0"],
            )))
            .expect("added");

        let (inventory, problems) = backends.enumerate();
        assert_eq!(inventory.sensors.len(), 1);
        assert_eq!(inventory.sensors[0].id.as_str(), "usb/aquaero/temp/0");
        assert_eq!(problems.len(), 1, "the stray is reported, not swallowed");
    }

    #[test]
    fn a_backend_that_cannot_be_enumerated_is_reported_and_skipped() {
        let mut backends = Backends::new();
        let mut broken = Stub::new("usb/aquaero", vec!["usb/aquaero/temp/0"]);
        broken.fail_enumerate = true;
        backends.add(Box::new(broken)).expect("added");

        let (inventory, problems) = backends.enumerate();
        assert_eq!(inventory.sensors, [] as [SensorDescriptor; 0]);
        assert_eq!(problems.len(), 1);
    }

    #[test]
    fn a_write_reaches_the_backend_that_owns_the_control() {
        let mut backends = Backends::new();
        backends.add(Box::new(MockBackend::new())).expect("mock");
        backends
            .add(Box::new(Stub::new("lpc/nct6791d", vec![])))
            .expect("stub");

        let control = ControlId::new("mock/board/control/1").expect("id");
        backends.prepare(&control).expect("save routed");
        backends
            .write(&control, Duty::new(40.0))
            .expect("write routed");

        // And a control nobody owns is refused rather than sent somewhere.
        let stranger = ControlId::new("gpu/nvidia/control/0").expect("id");
        assert!(matches!(
            backends.write(&stranger, Duty::new(40.0)),
            Err(BackendError::Unknown(_))
        ));
    }

    #[test]
    fn restoring_everything_continues_past_a_failure() {
        // This runs on the way out and after a fault. One device refusing must
        // not leave the rest of the machine in manual mode.
        let mut backends = Backends::new();
        backends.add(Box::new(MockBackend::new())).expect("mock");

        let known = ControlId::new("mock/board/control/1").expect("id");
        let stranger = ControlId::new("gpu/nvidia/control/0").expect("id");
        let problems = backends.restore_all(&[stranger.clone(), known.clone()]);

        assert_eq!(problems.len(), 1);
        assert_eq!(problems[0].0, stranger);
    }

    /// A backend that records how its controls were handed to it: each call
    /// of `write_many` and `restore_many` as the list it was given.
    struct Batches {
        prefix: &'static str,
        calls: std::sync::Arc<std::sync::Mutex<Vec<Vec<String>>>>,
    }

    impl SensorSource for Batches {
        fn id(&self) -> &str {
            self.prefix
        }

        fn enumerate(&mut self) -> Result<Inventory, BackendError> {
            Ok(Inventory::default())
        }

        fn read(&mut self, _out: &mut Readings) -> Result<(), BackendError> {
            Ok(())
        }
    }

    impl Backend for Batches {
        fn write(&mut self, _control: &ControlId, _duty: Duty) -> Result<(), BackendError> {
            Ok(())
        }

        fn restore(&mut self, _control: &ControlId) -> Result<(), BackendError> {
            Ok(())
        }

        fn write_many(&mut self, writes: &[(ControlId, Duty)]) -> Vec<Result<(), BackendError>> {
            self.calls.lock().expect("calls").push(
                writes
                    .iter()
                    .map(|(control, _)| control.to_string())
                    .collect(),
            );
            writes
                .iter()
                .map(|(control, _)| {
                    if control.as_str().ends_with("/2") {
                        Err(BackendError::Busy("refused".to_owned()))
                    } else {
                        Ok(())
                    }
                })
                .collect()
        }

        fn restore_many(
            &mut self,
            controls: &[ControlId],
            _deadline: Option<std::time::Instant>,
        ) -> Vec<Result<(), BackendError>> {
            self.calls
                .lock()
                .expect("calls")
                .push(controls.iter().map(ToString::to_string).collect());
            controls.iter().map(|_| Ok(())).collect()
        }
    }

    /// ADR-0199: every duty of a pass reaches its backend in one call, each
    /// answer comes back in the order given, and a control nobody owns is
    /// refused where it stands.
    #[test]
    fn a_backend_is_handed_its_controls_together() {
        let calls = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let mut backends = Backends::new();
        backends
            .add(Box::new(Batches {
                prefix: "lpc/nct6687d",
                calls: std::sync::Arc::clone(&calls),
            }))
            .expect("batches");
        backends.add(Box::new(MockBackend::new())).expect("mock");
        let id = |text: &str| ControlId::new(text).expect("id");
        let mock = id("mock/board/control/1");
        backends.prepare(&mock).expect("save");

        let answers = backends.write_all(&[
            (id("lpc/nct6687d/control/1"), Duty::new(40.0)),
            (mock.clone(), Duty::new(50.0)),
            (id("gpu/nvidia/control/0"), Duty::new(60.0)),
            (id("lpc/nct6687d/control/2"), Duty::new(70.0)),
        ]);

        assert!(answers[0].is_ok(), "{answers:?}");
        assert!(answers[1].is_ok(), "{answers:?}");
        assert!(
            matches!(answers[2], Err(BackendError::Unknown(_))),
            "{answers:?}"
        );
        assert!(
            matches!(answers[3], Err(BackendError::Busy(_))),
            "{answers:?}"
        );
        assert_eq!(
            *calls.lock().expect("calls"),
            vec![vec![
                "lpc/nct6687d/control/1".to_owned(),
                "lpc/nct6687d/control/2".to_owned()
            ]]
        );

        calls.lock().expect("calls").clear();
        let problems = backends.restore_all(&[
            id("lpc/nct6687d/control/2"),
            mock,
            id("lpc/nct6687d/control/1"),
        ]);
        assert!(problems.is_empty(), "{problems:?}");
        assert_eq!(
            *calls.lock().expect("calls"),
            vec![vec![
                "lpc/nct6687d/control/2".to_owned(),
                "lpc/nct6687d/control/1".to_owned()
            ]]
        );
    }
}
