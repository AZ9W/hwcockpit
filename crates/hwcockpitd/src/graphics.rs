// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The graphics classes, along one trait (ADR-0178).
//!
//! Three classes do almost the same thing: the graphics in an Intel
//! processor (`crates/hwcockpitd/src/gpu.rs`), the NVIDIA cards (`nvidia.rs`)
//! and the AMD cards (`amd.rs`). Each opens a vendor interface that may be
//! missing, keeps its adapters' places across restarts, describes them in
//! `system.info`, may write a section of the hardware report, and offers
//! sampled sources under `gpu/<vendor>/`. [`GraphicsClass`] is that much;
//! what a class found when it opened is [`Found`].
//!
//! The start, the places, `system.info` and the report go through
//! [`CLASSES`] in its order - Intel, NVIDIA, AMD - instead of naming each
//! vendor. A further class is a file of its own and a line in that list, and
//! beside them what the configuration's file format asks: a list of its own
//! (`gpu_<vendor>` in `crates/hwcockpit-config/src/lib.rs`, its check and its
//! schema) and the field [`Anchored`] keeps it in.
//!
//! The other hardware classes - the mainboard, the processor, the memory,
//! the drives, the network - are not graphics and stay as they are
//! (ADR-0178).

use hwcockpit_config::{Anchor, Places};
use hwcockpit_engine::backend::{Backend, SensorSource};
use hwcockpit_ipc::GraphicsInfo;

use crate::slots::{Anchored, Anchors};

/// One class of graphics adapters (ADR-0178).
///
/// Implemented by a unit type in the class's own file; the instance in
/// [`CLASSES`] is all there is of it.
pub(crate) trait GraphicsClass: Sync {
    /// Its list of places in `state\places.json`, `gpu_<vendor>` (ADR-0228):
    /// also the name a configuration from before ADR-0228 held it under,
    /// checked against this machine when such a file is imported
    /// (`from_another_machine` in `crates/hwcockpitd/src/ipc/handlers/config.rs`).
    fn section(&self) -> &'static str;

    /// That list as `places` holds it.
    fn stored<'c>(&self, places: &'c Places) -> &'c Vec<Anchor>;

    /// That list, to be written.
    fn stored_mut<'c>(&self, places: &'c mut Places) -> &'c mut Vec<Anchor>;

    /// The places it hands out while it opens, as `anchored` keeps them.
    fn anchors<'a>(&self, anchored: &'a Anchored) -> &'a Anchors;

    /// Opens the class at the places `anchors` holds, or says there is none:
    /// `None` where its interface or its adapters are missing, said in the
    /// log as the class says it. Never an error - a machine without this
    /// class is a machine (AGENTS.md, rule 8).
    ///
    /// `driver_usable` is whether PawnIO can be used; a class that reads
    /// part of its adapters through it leaves that part out without it.
    fn open(&self, driver_usable: bool, anchors: &Anchors) -> Option<Box<dyn Found>>;

    /// Says in the log what its interface answers in the service's session,
    /// once every class is opened. Nothing, unless the class has a probe.
    fn report_at_start(&self) {}

    /// Its section of the hardware report, where it has one.
    fn report(&self) -> Option<fn(&mut String)> {
        None
    }
}

/// What a graphics class found when it opened.
pub(crate) trait Found {
    /// Its adapters as `system.info` describes them, in its own order.
    fn describe(&self) -> Vec<GraphicsInfo>;

    /// What of it goes on the writable side, behind the hardware lock -
    /// asked before [`Found::sampled`] takes it apart. Nothing, unless the
    /// class has controls it writes.
    fn written(&self) -> Option<Box<dyn Backend>> {
        None
    }

    /// Its sources on the read-only side, each on a sampler thread of its own
    /// (ADR-0060).
    fn sampled(self: Box<Self>) -> Vec<Box<dyn SensorSource>>;

    /// Takes the registry of the proofs on this machine, before
    /// [`Found::written`] is asked: what it writes may be taken over only
    /// once its proof has passed, or by the proof run itself. Nothing, unless
    /// the class's writing waits for a proof - the NVIDIA cards' coolers
    /// (ADR-0177, ADR-0188).
    fn remember(&mut self, _proven: &crate::proven::Proven) {}

    /// The outputs a proof run may prove by their card's model, shared with
    /// the protocol (ADR-0188). None, unless the class offers such a proof:
    /// the NVIDIA cards written through the newer coolers' interface.
    fn models(&self) -> Option<crate::nvidia::Models> {
        None
    }

    /// The prefixes of its devices that cannot be told apart from another of
    /// the machine, `gpu/nvidia/<n>` (ADR-0228): their outputs are
    /// offered and not regulated until somebody says which is which. None,
    /// unless the class has such devices: two NVIDIA cards of one model.
    fn unassigned(&self) -> Vec<String> {
        Vec::new()
    }

    /// Its readings that declare how far they are to be trusted (ADR-0047), by
    /// prefix - asked before [`Found::sampled`] takes it apart.
    /// Nothing, unless the class reads something on its template's word
    /// alone: the NVIDIA cards' fans read through the newer coolers'
    /// interface (`crates/hwcockpitd/src/nvidia.rs`).
    fn trust(&self) -> Vec<hwcockpit_ipc::SourceTrust> {
        Vec::new()
    }

    /// The prefix of the graphics in the processor, where this class read
    /// it: where the processor's telemetry puts its die (ADR-0184). None,
    /// unless the class is the processor's own graphics.
    fn processor_graphics(&self) -> Option<String> {
        None
    }

    /// Takes the processor's telemetry of that graphics, or hands it back
    /// where it has no such adapter (ADR-0184).
    fn with_telemetry(
        &mut self,
        share: crate::telemetry::Share,
    ) -> Option<crate::telemetry::Share> {
        Some(share)
    }
}

/// Every graphics class, in the order the start opens them, `system.info`
/// lists them and the report writes them: the graphics in the processor
/// first, then the cards on the bus. The order does not move between starts,
/// so the overview draws them in an order that does not either.
pub(crate) static CLASSES: [&dyn GraphicsClass; 3] = [
    &crate::gpu::Class,
    &crate::nvidia::Class,
    &crate::amd::Class,
];

#[cfg(test)]
mod tests {
    use super::*;

    /// The classes in their order, each with its own list in the
    /// configuration - the order the start, `system.info` and the report
    /// follow.
    #[test]
    fn the_classes_are_intel_then_nvidia_then_amd() {
        let sections: Vec<&str> = CLASSES.iter().map(|class| class.section()).collect();
        assert_eq!(sections, ["gpu_intel", "gpu_nvidia", "gpu_amd"]);
    }

    /// Each class reads and writes its own list of the configuration and its
    /// own places, and no other's.
    #[test]
    fn each_class_keeps_its_own_list() {
        let anchored = Anchored::default();
        let mut config = Places::default();
        for (slot, class) in (0u32..).zip(CLASSES) {
            class.stored_mut(&mut config).push(Anchor {
                slot,
                fingerprint: class.section().to_owned(),
            });
            class.anchors(&anchored).publish(vec![Anchor {
                slot,
                fingerprint: class.section().to_owned(),
            }]);
        }
        assert_eq!(config.gpu_intel[0].fingerprint, "gpu_intel");
        assert_eq!(config.gpu_nvidia[0].fingerprint, "gpu_nvidia");
        assert_eq!(config.gpu_amd[0].fingerprint, "gpu_amd");
        assert_eq!(anchored.gpu_intel.taken()[0].slot, 0);
        assert_eq!(anchored.gpu_nvidia.taken()[0].slot, 1);
        assert_eq!(anchored.gpu_amd.taken()[0].slot, 2);
        for class in CLASSES {
            assert_eq!(class.stored(&config).len(), 1, "{}", class.section());
        }
    }

    /// The report has a section for the NVIDIA and the AMD cards, and none
    /// for the graphics in a processor.
    #[test]
    fn the_graphics_in_a_processor_have_no_report_section() {
        let sections: Vec<bool> = CLASSES
            .iter()
            .map(|class| class.report().is_some())
            .collect();
        assert_eq!(sections, [false, true, true]);
    }
}
