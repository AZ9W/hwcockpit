// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Which device holds which place in the identifiers.
//!
//! Windows hands out its numbers afresh whenever it enumerates - drives
//! (ADR-0033) and network interfaces (ADR-0035) alike, and the service
//! enumerates again after waking and on `sensors.rescan` (ADR-0027). Pull one
//! drive out of a machine and the ones behind it move up; switch an adapter off
//! and on and it comes back as another number, which Microsoft says of
//! `InterfaceIndex` in so many words. A curve that followed `storage/1` would
//! follow another drive without anybody having touched it.
//!
//! So a device keeps the place it was first given, recognised by a short
//! digest of something that does not move: the serial number of a drive,
//! the interface GUID of a network card. A new device asks for a place and
//! gets it where it is still free, the lowest free one otherwise.
//!
//! What it asks for differs by class, and only the class knows which is
//! right. A drive asks for its Windows number, so that `storage/0` is
//! `PhysicalDrive0` on the ordinary machine that never changes. An
//! interface asks for its position in the enumeration instead: Windows
//! numbers this machine's three interfaces 8, 9 and 12, and there is
//! nothing behind those numbers to keep - they are the very numbers
//! Microsoft says not to rely on. `network/0` is the first interface
//! Windows lists, and `network/8` is nothing at all.
//!
//! A place stays with its device even while the device is gone: a curve
//! that follows `storage/0` means that drive, and a new one plugged in is
//! not it. The sensors of a device that is away are missing, which is what
//! a missing reading is for (ADR-0026).
//!
//! A device with nothing to recognise it by - some USB bridges report no
//! serial number - is given a place every time, which is the honest
//! outcome: there is nothing to recognise it by.
//!
//! The places are written down and read back at the next start, so they hold
//! over a reboot as well. What does that writing is the control loop: the
//! backend hands out places whenever it looks at the machine, and the loop
//! saves the difference to what `state\places.json` holds (ADR-0228;
//! `crate::places`).

use std::sync::{Arc, Mutex, PoisonError};

use hwcockpit_config::Anchor;

/// The places one class of devices holds, for the control loop to read.
///
/// Written by whichever backend hands them out, read by the loop. Cloning
/// it is cheap: it is a handle to the one list.
#[derive(Debug, Clone, Default)]
pub(crate) struct Anchors(Arc<Mutex<Vec<Anchor>>>);

impl Anchors {
    /// The places as they stand after the last look.
    pub(crate) fn taken(&self) -> Vec<Anchor> {
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    /// Publishes what a look handed out.
    pub(crate) fn publish(&self, anchors: Vec<Anchor>) {
        *self.0.lock().unwrap_or_else(PoisonError::into_inner) = anchors;
    }
}

/// Every class that keeps places, in one value.
///
/// Every class's list of `state\places.json`, written in one write: a machine
/// that sees its first drive and its first interface in the same cycle
/// saves once rather than twice.
#[derive(Debug, Clone, Default)]
pub(crate) struct Anchored {
    /// The places of the drives (F-034, ADR-0033).
    pub(crate) drives: Anchors,
    /// And of the network interfaces (F-036, ADR-0035).
    pub(crate) networks: Anchors,
    /// And of the Intel graphics adapters (ADR-0024). Each graphics class names
    /// its own (`GraphicsClass::anchors` in
    /// `crates/hwcockpitd/src/graphics.rs`, ADR-0178).
    pub(crate) gpu_intel: Anchors,
    /// And of the NVIDIA cards (ADR-0041).
    pub(crate) gpu_nvidia: Anchors,
    /// And of the AMD cards (ADR-0118).
    pub(crate) gpu_amd: Anchors,
    /// Where they are written down, `state\places.json` (ADR-0228): in memory
    /// only where nothing gave a file - a test, or a run without a data
    /// directory of its own.
    pub(crate) kept: crate::places::KeptPlaces,
    /// Who writes them down, when it is not to be the caller.
    ///
    /// Writing the places means a write to disk: a fresh file, a flush and a
    /// durable rename. The control loop reaches this
    /// point when a drive has come or gone, and it must no more wait for a
    /// disk there than it waits for a bus - the line below the call says so
    /// about the re-enumeration it sits beside.
    ///
    /// `None` is "whoever asked writes them", and that is the right answer
    /// twice over: at start-up there is no loop yet to hold up, and in a test
    /// what is asserted has happened by the time it is looked at.
    ///
    /// The message carries nothing on purpose. Whoever writes them reads the
    /// places as they stand at that moment and compares them with the
    /// kept ones, so a wake that arrives late still writes what is true
    /// rather than what was, and two wakes in a row cost one comparison.
    scribe: Option<std::sync::mpsc::Sender<()>>,
}

impl Anchored {
    /// Places to be handed out and written down into `kept`.
    pub(crate) fn keeping(kept: crate::places::KeptPlaces) -> Self {
        Self {
            kept,
            ..Self::default()
        }
    }

    /// Asks for the places to be written down, and says whether anybody took
    /// the errand.
    ///
    /// `false` means the caller writes them itself. That covers both the
    /// start-up path and a writer that has already ended - a service on its
    /// way out has no reason to insist, but it must not silently drop the
    /// change either.
    pub(crate) fn handed_over(&self) -> bool {
        self.scribe
            .as_ref()
            .is_some_and(|scribe| scribe.send(()).is_ok())
    }

    /// The same places, with somebody to write them down from now on.
    pub(crate) fn written_by(&mut self, scribe: std::sync::mpsc::Sender<()>) {
        self.scribe = Some(scribe);
    }

    /// The places alone, without the way to whoever writes them.
    ///
    /// What that writer is handed. An `Anchored` carrying a sender into the
    /// writer's own channel would hold the channel open for as long as the
    /// writer lives, and the writer ends when the channel closes.
    pub(crate) fn places_only(&self) -> Self {
        Self {
            scribe: None,
            ..self.clone()
        }
    }
}

/// Which device is `<class>/0`, which is `<class>/1`, and so on.
///
/// One of these per class of device; what they hold is described at the top
/// of this file.
#[derive(Debug, Default)]
pub(crate) struct Slots {
    /// The digest of the device that holds each place, in order.
    held: Vec<Option<String>>,
}

impl Slots {
    /// The places a previous run wrote down.
    ///
    /// A device that was here before keeps what it had, whatever number
    /// Windows gives it today - and the place of one that is not here today
    /// stays its own, so that plugging a drive in does not hand it somebody
    /// else's curve.
    ///
    /// A place beyond `MAX_SLOT` is passed over. The check of the file refuses
    /// it, but this list is grown to the highest place it is given, and a file
    /// that reached here some other way must not make that a hundred gigabytes
    /// at every start. Its device is given a place afresh, which is what
    /// happens to one that was never seen.
    pub(crate) fn seeded(stored: &[Anchor]) -> Self {
        let mut held: Vec<Option<String>> = Vec::new();
        for anchor in stored {
            if anchor.slot > hwcockpit_config::MAX_SLOT {
                continue;
            }
            let slot = anchor.slot as usize;
            if held.len() <= slot {
                held.resize(slot + 1, None);
            }
            if let Some(holder) = held.get_mut(slot) {
                *holder = Some(anchor.fingerprint.clone());
            }
        }
        Self { held }
    }

    /// What it holds, in the shape `state\places.json` keeps it in.
    ///
    /// Only the places with a device behind them: an empty one is a gap in
    /// the numbering, not something to write down.
    pub(crate) fn table(&self) -> Vec<Anchor> {
        self.held
            .iter()
            .enumerate()
            .filter_map(|(slot, held)| {
                held.as_ref().map(|fingerprint| Anchor {
                    slot: slot_of(slot),
                    fingerprint: fingerprint.clone(),
                })
            })
            .collect()
    }

    /// The place this device holds, remembering it for the next look.
    ///
    /// `asks_for` is the place the class would like it to have where
    /// nothing else holds that place - a first guess and nothing more; what
    /// each class asks for is at the top of this file. `fingerprint` is
    /// what the device is recognised by, and `taken` collects the places
    /// this round has handed out, so that two devices in one look cannot be
    /// given the same one.
    pub(crate) fn of(
        &mut self,
        asks_for: u32,
        fingerprint: Option<&str>,
        taken: &mut Vec<u32>,
    ) -> u32 {
        // One it has held before.
        if let Some(slot) = fingerprint.and_then(|mark| {
            self.held
                .iter()
                .position(|held| held.as_deref() == Some(mark))
        }) {
            let slot = slot_of(slot);
            taken.push(slot);
            return slot;
        }

        // What it asked for, where nothing else has claimed it.
        let free = |slot: u32, held: &[Option<String>]| {
            !taken.contains(&slot) && held.get(slot as usize).is_none_or(Option::is_none)
        };
        let mut slot = asks_for;
        if !free(slot, &self.held) {
            // One place past what is held and what this round has taken is
            // free by counting, so the search ends there at the latest.
            let last = slot_of(self.held.len() + taken.len());
            slot = (0..=last)
                .find(|number| free(*number, &self.held))
                .unwrap_or(last);
        }

        if self.held.len() <= slot as usize {
            self.held.resize(slot as usize + 1, None);
        }
        if let Some(holder) = self.held.get_mut(slot as usize) {
            *holder = fingerprint.map(str::to_owned);
        }
        taken.push(slot);
        slot
    }
}

/// Where each device of one class goes, in the order they were found.
///
/// The three lines every class was writing out for itself, in one place that a
/// test can reach without the hardware. A class that only calls this cannot get
/// the order of the arguments wrong, and a class that forgets to pass its
/// fingerprints has a test to say so - which is what was missing when the
/// graphics were first given places: breaking the wiring there failed nothing.
///
/// `marks` is one entry per device, in the order the system listed them:
/// `None` for a device with nothing to recognise it by. Back come the place
/// for each, and the table to write down.
pub(crate) fn places(marks: &[Option<String>], stored: &[Anchor]) -> (Vec<u32>, Vec<Anchor>) {
    let mut slots = Slots::seeded(stored);
    let mut taken = Vec::new();
    let places = marks
        .iter()
        .enumerate()
        .map(|(position, mark)| slots.of(slot_of(position), mark.as_deref(), &mut taken))
        .collect();
    (places, slots.table())
}

/// A place as a number, for the identifiers.
#[expect(
    clippy::cast_possible_truncation,
    reason = "a machine with four thousand million drives is not one with fans"
)]
pub(crate) fn slot_of(index: usize) -> u32 {
    index as u32
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A digest of the shape the service writes.
    fn mark(letter: char) -> String {
        std::iter::repeat_n(letter, 16).collect()
    }

    fn anchor(slot: u32, letter: char) -> Anchor {
        Anchor {
            slot,
            fingerprint: mark(letter),
        }
    }

    #[test]
    fn a_device_keeps_its_place_when_the_one_before_it_is_pulled_out() {
        let mut slots = Slots::default();

        let mut taken = Vec::new();
        assert_eq!(slots.of(0, Some(&mark('a')), &mut taken), 0);
        assert_eq!(
            slots.of(1, Some(&mark('b')), &mut taken),
            1,
            "its own number is free"
        );

        // The machine is looked at again with the first drive gone: Windows
        // now calls the second one PhysicalDrive0.
        let mut taken = Vec::new();
        assert_eq!(
            slots.of(0, Some(&mark('b')), &mut taken),
            1,
            "the same drive, so the same place - a curve keeps following it"
        );

        // A new drive does not get the place of the one that was pulled
        // out: that place is still its, and a curve pointing at it means
        // that drive. So the new one goes behind both.
        assert_eq!(slots.of(1, Some(&mark('c')), &mut taken), 2);
    }

    /// A place no machine reaches, in a file that came past the check, is
    /// passed over rather than made a list that long - before this, `u32::MAX`
    /// asked for some hundred gigabytes at every start.
    #[test]
    fn a_place_beyond_the_bound_is_passed_over() {
        let stored = vec![anchor(u32::MAX, 'b'), anchor(1, 'a')];
        let slots = Slots::seeded(&stored);
        assert_eq!(slots.table(), vec![anchor(1, 'a')]);
    }

    #[test]
    fn a_device_keeps_the_place_a_previous_run_wrote_down() {
        let stored = vec![anchor(3, 'b'), anchor(0, 'a')];
        let mut slots = Slots::seeded(&stored);
        let mut taken = Vec::new();

        // Windows calls it PhysicalDrive0 today; the file says it is the
        // drive that holds place three, and the file wins.
        assert_eq!(slots.of(0, Some(&mark('b')), &mut taken), 3);
        // And the drive that is not in the machine today keeps its place:
        // a new one goes behind it rather than into it.
        assert_eq!(slots.of(1, Some(&mark('c')), &mut taken), 1);

        let table = slots.table();
        assert_eq!(table.len(), 3, "{table:?}");
        assert!(table.contains(&anchor(0, 'a')));
        assert!(table.contains(&anchor(1, 'c')));
    }

    #[test]
    fn what_is_written_down_is_what_the_places_hold() {
        let mut slots = Slots::default();
        let mut taken = Vec::new();
        assert!(slots.table().is_empty(), "nothing seen, nothing written");

        slots.of(0, Some(&mark('a')), &mut taken);
        slots.of(1, None, &mut taken);

        let table = slots.table();
        assert_eq!(
            table.len(),
            1,
            "a device with nothing to know it by holds nothing lasting: {table:?}"
        );
        assert_eq!(table[0].slot, 0);
        assert_eq!(table[0].fingerprint, mark('a'));
    }

    #[test]
    fn a_device_without_a_fingerprint_is_given_a_place_rather_than_recognised() {
        let mut slots = Slots::default();
        let mut taken = Vec::new();

        assert_eq!(slots.of(0, None, &mut taken), 0);
        assert_eq!(
            slots.of(0, None, &mut taken),
            1,
            "two devices that look alike are two devices, not one twice"
        );
    }

    #[test]
    fn nothing_is_published_before_a_look() {
        let anchors = Anchors::default();
        assert_eq!(anchors.taken(), [] as [Anchor; 0]);

        anchors.publish(vec![anchor(0, 'a')]);
        assert_eq!(anchors.taken(), vec![anchor(0, 'a')]);
    }

    /// The case, on the class it was found in.
    ///
    /// Two graphics adapters, anchored. The first one is taken out of the
    /// machine, and the question is what the second one is called on the next
    /// start. Numbered by the enumeration it would become `0` - and every
    /// curve, every chart and every hour of history written about `0` would
    /// now be about a different card, with nothing anywhere to say so.
    #[test]
    fn a_device_that_is_gone_does_not_hand_its_place_on() {
        let stored = vec![
            Anchor {
                slot: 0,
                fingerprint: "aaaaaaaaaaaaaaaa".to_owned(),
            },
            Anchor {
                slot: 1,
                fingerprint: "bbbbbbbbbbbbbbbb".to_owned(),
            },
        ];
        let mut slots = Slots::seeded(&stored);
        let mut taken = Vec::new();

        // Only the second card is here, and it is now first in the
        // enumeration - so it asks for place 0.
        let slot = slots.of(0, Some("bbbbbbbbbbbbbbbb"), &mut taken);

        assert_eq!(slot, 1, "it keeps what it held, not what it asked for");
        assert_eq!(
            slots.table(),
            stored,
            "and the place of the card that is gone stays its own"
        );
    }

    /// What the classes actually call, with the case that matters: the first of
    /// two devices is gone, so the second is now listed first - and must not
    /// take the first one's place.
    #[test]
    fn the_places_of_a_class_follow_the_devices_and_not_the_order() {
        let stored = vec![
            Anchor {
                slot: 0,
                fingerprint: mark('a'),
            },
            Anchor {
                slot: 1,
                fingerprint: mark('b'),
            },
        ];

        let (given, table) = places(&[Some(mark('b'))], &stored);

        assert_eq!(given, vec![1], "it keeps what it held");
        assert_eq!(table, stored, "and the absent one keeps its place too");
    }

    /// What the writer of the places is handed shares every class's list -
    /// the three graphics lists among them (ADR-0178 keeps them per vendor) -
    /// so a place handed out after the hand-over is still written down.
    #[test]
    fn the_places_alone_share_every_class_s_list() {
        let anchored = Anchored::default();
        let alone = anchored.places_only();
        anchored.drives.publish(vec![anchor(0, 'a')]);
        anchored.networks.publish(vec![anchor(0, 'b')]);
        anchored.gpu_intel.publish(vec![anchor(0, 'c')]);
        anchored.gpu_nvidia.publish(vec![anchor(1, 'd')]);
        anchored.gpu_amd.publish(vec![anchor(2, 'e')]);

        assert_eq!(alone.drives.taken(), vec![anchor(0, 'a')]);
        assert_eq!(alone.networks.taken(), vec![anchor(0, 'b')]);
        assert_eq!(alone.gpu_intel.taken(), vec![anchor(0, 'c')]);
        assert_eq!(alone.gpu_nvidia.taken(), vec![anchor(1, 'd')]);
        assert_eq!(alone.gpu_amd.taken(), vec![anchor(2, 'e')]);
        assert!(!alone.handed_over(), "and without the way to the writer");
    }

    /// And without fingerprints it is the order again - which is what a class
    /// that forgot to pass them would get, and why the test above exists.
    #[test]
    fn a_class_that_recognises_nothing_falls_back_to_the_order() {
        let stored = vec![Anchor {
            slot: 0,
            fingerprint: mark('a'),
        }];

        let (given, _) = places(&[None, None], &stored);

        assert_eq!(given, vec![1, 2], "place 0 is still the absent device\'s");
    }
}
