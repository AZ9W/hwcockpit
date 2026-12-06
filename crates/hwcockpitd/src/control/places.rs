// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Writing down which device holds which place.
//!
//! The places themselves live in `crate::slots`; this is the half that reaches
//! `state\places.json` (`crate::places`, ADR-0228) - and the thread that keeps
//! it off the control loop. Cut out of `main.rs` by ADR-0070.

use tracing::{info, warn};

use crate::graphics::CLASSES;
use crate::places::KeptPlaces;
use crate::slots;

/// Starts the thread that writes the places down, and points the places at it.
///
/// The loop reaches `write_down_places` when a drive has come or gone, and what
/// that costs is a write of `state\places.json` - a fresh file, a flush and a
/// durable rename (ADR-0228). The line beside it already says that a
/// re-enumeration goes on a thread of its own because it must not happen where
/// somebody is waiting for it; a disk is the same argument.
///
/// The thread is not kept and never joined. It ends when the last sender is
/// dropped, and a service on its way out with one errand still in the queue
/// loses nothing: the places are read from the devices again at the next
/// start, and `write_down_places` runs there before the first pass. What must
/// not happen is a half-written file, and that is the atomic rename's job,
/// not this one's (ADR-0060).
pub(crate) fn write_places_beside_the_loop(anchored: &mut slots::Anchored) {
    let (scribe, errands) = std::sync::mpsc::channel();
    let places = anchored.places_only();

    match std::thread::Builder::new()
        .name("hwcockpit-places".to_owned())
        .spawn(move || {
            while errands.recv().is_ok() {
                write_down_places(&places);
            }
        }) {
        Ok(_) => anchored.written_by(scribe),
        // The loop then writes them itself, as it did before this existed. A
        // machine that cannot start a thread has worse trouble than a pass
        // that waits for a disk, and refusing to regulate over it would be
        // the wrong end to give way at (rule 5).
        Err(problem) => warn!(
            problem = %problem,
            "the places will be written down on the control loop"
        ),
    }
}

/// The places a previous run wrote down, ready for the devices to be opened.
///
/// The graphics are seeded here because they are given their places while the
/// device is opened - each class from its own list, in the classes' order
/// (ADR-0178); the drives and the interfaces read theirs out of the kept places
/// themselves, when their followers are built (`storage::Kept::following`,
/// `network::Kept::following`).
pub(crate) fn places_from(kept: &KeptPlaces) -> slots::Anchored {
    let anchored = slots::Anchored::keeping(kept.clone());
    let places = kept.places();
    for class in CLASSES {
        class
            .anchors(&anchored)
            .publish(class.stored(&places).clone());
    }
    anchored
}

/// Writes down which device holds which place, when that changed.
///
/// Windows numbers drives and network interfaces afresh at every enumeration,
/// so the numbers alone would let a curve follow another drive after a reboot,
/// or another card after somebody switched an adapter off and on. The service
/// therefore keeps the places against the devices that hold them (ADR-0033;
/// ADR-0035), in `state\places.json` (ADR-0228) - device state, beside the
/// other device state, and not a change of the configuration: no revision, no
/// backup, no conflict for an editor open while a drive comes.
///
/// Called at the start and after every enumeration, and it writes only when
/// what the devices were given differs from what stands in the file: on an
/// ordinary machine that is once, the first time it runs with them. All
/// classes go in one write. A write that fails is said and not insisted
/// upon - a service that cannot write its state still has fans to regulate,
/// and the places hold for this run either way.
pub(crate) fn write_down_places(anchored: &slots::Anchored) {
    let mut places = hwcockpit_config::Places {
        drives: anchored.drives.taken(),
        networks: anchored.networks.taken(),
        ..hwcockpit_config::Places::default()
    };
    // Each graphics class's places, in the classes' order (ADR-0178).
    for class in CLASSES {
        *class.stored_mut(&mut places) = class.anchors(anchored).taken();
    }
    let (drives, networks) = (places.drives.len(), places.networks.len());
    let graphics = places.gpu_intel.len() + places.gpu_nvidia.len() + places.gpu_amd.len();
    match anchored.kept.keep(places) {
        Ok(false) => {}
        Ok(true) => info!(
            drives,
            networks, graphics, "the places of the devices were written down"
        ),
        Err(problem) => warn!(
            problem = %problem,
            "the places of the devices could not be written down - they hold for this run"
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{FakeAdl, Scratch, amd_cards};
    use hwcockpit_config::{Anchor, Places};

    // The places of the graphics, pinned before the graphics classes are cut
    // along one trait (ADR-0178): three lists, one per vendor, each read in
    // at the start and written back when it changed - since ADR-0228 in
    // `state\places.json` rather than in the configuration.

    fn anchor(slot: u32, fingerprint: &str) -> Anchor {
        Anchor {
            slot,
            fingerprint: fingerprint.to_owned(),
        }
    }

    /// What the made-up AMD card is recognised by.
    fn amd_mark() -> String {
        let anchors = slots::Anchors::default();
        drop(amd_cards(&FakeAdl::overdrive_n(), &anchors));
        let taken = anchors.taken();
        assert_eq!(taken.len(), 1, "the card has a path to be recognised by");
        taken[0].fingerprint.clone()
    }

    /// The prefix the made-up AMD card gets, opened at these places.
    fn amd_prefix(anchored: &slots::Anchored) -> String {
        let cards = amd_cards(&FakeAdl::overdrive_n(), &anchored.gpu_amd).expect("one card");
        let described = cards.describe();
        assert_eq!(described.len(), 1);
        described[0].prefix.clone()
    }

    /// Each graphics class is seeded from its own list, and the drives and
    /// the interfaces are not seeded here at all - they read theirs when
    /// their followers are built.
    #[test]
    fn the_start_seeds_each_graphics_class_from_its_own_list() {
        let kept = KeptPlaces::holding(Places {
            drives: vec![anchor(0, "1111111111111111")],
            networks: vec![anchor(0, "2222222222222222")],
            gpu_intel: vec![anchor(0, "3333333333333333")],
            gpu_nvidia: vec![anchor(1, "4444444444444444")],
            gpu_amd: vec![anchor(2, "5555555555555555")],
        });
        let anchored = places_from(&kept);

        assert_eq!(
            anchored.gpu_intel.taken(),
            vec![anchor(0, "3333333333333333")]
        );
        assert_eq!(
            anchored.gpu_nvidia.taken(),
            vec![anchor(1, "4444444444444444")]
        );
        assert_eq!(
            anchored.gpu_amd.taken(),
            vec![anchor(2, "5555555555555555")]
        );
        assert_eq!(anchored.drives.taken(), [] as [Anchor; 0]);
        assert_eq!(anchored.networks.taken(), [] as [Anchor; 0]);
    }

    /// Every graphics list reaches its own section of the kept places, in
    /// one write; and places that stand as the file says are not written
    /// again.
    #[test]
    fn every_graphics_list_is_written_down_and_only_when_it_changed() {
        let scratch = Scratch::new();
        let path = scratch.path().join("state").join("places.json");
        let anchored = places_from(&KeptPlaces::at(path.clone()));
        anchored
            .gpu_intel
            .publish(vec![anchor(0, "3333333333333333")]);
        anchored
            .gpu_nvidia
            .publish(vec![anchor(0, "4444444444444444")]);
        anchored.gpu_amd.publish(vec![
            anchor(0, "5555555555555555"),
            anchor(1, "6666666666666666"),
        ]);

        write_down_places(&anchored);

        let places = KeptPlaces::at(path.clone()).places();
        assert_eq!(places.gpu_intel, vec![anchor(0, "3333333333333333")]);
        assert_eq!(places.gpu_nvidia, vec![anchor(0, "4444444444444444")]);
        assert_eq!(
            places.gpu_amd,
            vec![anchor(0, "5555555555555555"), anchor(1, "6666666666666666")]
        );
        let written = std::fs::metadata(&path)
            .and_then(|meta| meta.modified())
            .expect("written");

        write_down_places(&anchored);
        assert_eq!(
            std::fs::metadata(&path)
                .and_then(|meta| meta.modified())
                .expect("still there"),
            written,
            "nothing changed, nothing written"
        );
    }

    /// A drive not seen before is written down beside the configuration and not
    /// into it: no revision, no backup (ADR-0228 - the test its Planned list
    /// names). A machine where USB drives come and go used to make a backup by
    /// the account "service" for each of them, until the person's own backups
    /// fell out of the ten.
    #[test]
    fn a_new_drive_makes_no_revision_and_no_backup() {
        let scratch = Scratch::new();
        let settings = crate::settings::Settings::new(
            crate::settings::Store::at(scratch.path()),
            hwcockpit_config::Config::default(),
        );
        settings
            .writable()
            .expect("writable")
            .amend("test", |_| {})
            .expect("a configuration on disk");
        let revision = settings.revision();
        let backups = settings.backups().len();

        let anchored = places_from(&KeptPlaces::at(
            scratch.path().join("state").join("places.json"),
        ));
        for drive in 0..3u32 {
            let mut drives = anchored.drives.taken();
            drives.push(anchor(drive, &format!("{drive:016x}")));
            anchored.drives.publish(drives);
            write_down_places(&anchored);
        }

        assert_eq!(anchored.kept.places().drives.len(), 3);
        assert_eq!(settings.revision(), revision, "no revision");
        assert_eq!(settings.backups().len(), backups, "no backup");
        assert!(
            !std::fs::read_to_string(scratch.path().join("config.json"))
                .expect("the configuration")
                .contains("drives"),
            "the configuration holds no places"
        );
    }

    /// An AMD card keeps the place a previous run wrote down for it across
    /// a restart - whatever its position in ADL's list - and a start that
    /// finds it where the file says writes nothing.
    #[test]
    fn an_amd_card_keeps_its_place_across_a_restart() {
        let mark = amd_mark();
        let kept = KeptPlaces::holding(Places {
            gpu_amd: vec![anchor(2, &mark)],
            ..Places::default()
        });

        let anchored = places_from(&kept);
        assert_eq!(amd_prefix(&anchored), "gpu/amd/2");
        write_down_places(&anchored);

        assert_eq!(kept.places().gpu_amd, vec![anchor(2, &mark)]);
    }

    /// A card the file does not know takes the lowest free place - not the
    /// place of a card that is away - and the start writes both down.
    #[test]
    fn a_new_amd_card_takes_the_next_free_place_and_is_written_down() {
        let mark = amd_mark();
        let kept = KeptPlaces::holding(Places {
            gpu_amd: vec![anchor(0, "9999999999999999")],
            ..Places::default()
        });

        let anchored = places_from(&kept);
        assert_eq!(amd_prefix(&anchored), "gpu/amd/1");
        write_down_places(&anchored);

        assert_eq!(
            kept.places().gpu_amd,
            vec![anchor(0, "9999999999999999"), anchor(1, &mark)]
        );
    }

    /// The lists are per vendor: the AMD card's mark in another vendor's list
    /// gives it nothing there, and that list is written back as it was.
    #[test]
    fn a_vendor_s_places_are_its_own() {
        let mark = amd_mark();
        let kept = KeptPlaces::holding(Places {
            gpu_intel: vec![anchor(3, &mark)],
            gpu_nvidia: vec![anchor(4, &mark)],
            ..Places::default()
        });

        let anchored = places_from(&kept);
        assert_eq!(amd_prefix(&anchored), "gpu/amd/0");
        write_down_places(&anchored);

        let places = kept.places();
        assert_eq!(places.gpu_amd, vec![anchor(0, &mark)]);
        assert_eq!(places.gpu_intel, vec![anchor(3, &mark)]);
        assert_eq!(places.gpu_nvidia, vec![anchor(4, &mark)]);
    }

    /// An Intel adapter's place across a restart: written down by its
    /// device instance path at the first start, found there at the second -
    /// beside a new adapter, which takes the next free place.
    #[test]
    fn an_intel_adapter_keeps_its_place_across_a_restart() {
        use crate::testing::{FakeIntel, intel_graphics};

        let kept = KeptPlaces::holding(Places::default());
        let first = places_from(&kept);
        drop(intel_graphics(
            vec![FakeIntel::arc().at(2)],
            &first.gpu_intel,
        ));
        write_down_places(&first);
        let written = kept.places().gpu_intel;
        assert_eq!(written.len(), 1);
        assert_eq!(written[0].slot, 0);

        // The next start: a new adapter is listed before it.
        let second = places_from(&kept);
        let found = intel_graphics(
            vec![FakeIntel::arc().at(1), FakeIntel::arc().at(2)],
            &second.gpu_intel,
        );
        let prefixes: Vec<String> = found
            .iter()
            .map(|adapter| adapter.describe().prefix)
            .collect();
        assert_eq!(prefixes, ["gpu/intel/1", "gpu/intel/0"]);
        write_down_places(&second);
        let slots: Vec<u32> = kept
            .places()
            .gpu_intel
            .iter()
            .map(|anchor| anchor.slot)
            .collect();
        assert_eq!(slots, [0, 1]);
        assert_eq!(kept.places().gpu_intel[0], written[0]);
    }

    /// An NVIDIA card's place across a restart, where there is one card and
    /// one adapter to recognise it by.
    #[test]
    fn an_nvidia_card_keeps_its_place_across_a_restart() {
        use crate::testing::{FakeCard, nvidia_cards, nvidia_instance};

        let open = |anchored: &slots::Anchored| {
            nvidia_cards(
                vec![FakeCard::new()],
                vec![nvidia_instance(8)],
                Vec::new(),
                &anchored.gpu_nvidia,
            )
            .expect("one card")
            .describe()[0]
                .prefix
                .clone()
        };
        let mark = hwcockpit_hw::fingerprint::of(nvidia_instance(8).as_bytes());
        let places = Places {
            gpu_nvidia: vec![anchor(0, "9999999999999999"), anchor(1, &mark)],
            ..Places::default()
        };
        let kept = KeptPlaces::holding(places.clone());

        let anchored = places_from(&kept);
        assert_eq!(open(&anchored), "gpu/nvidia/1");
        write_down_places(&anchored);
        assert_eq!(kept.places(), places, "the places stood as written");
    }
}
