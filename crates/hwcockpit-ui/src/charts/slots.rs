// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Which colour - which slot of the palette - a device's lines are drawn in,
//! wherever they are drawn.
//!
//! A slot is a colour and a dash together (`look::SERIES`,
//! `look::SERIES_DASH`), and the palette has four (`MAX_LINES`). The
//! processor holds slot 1 - its package temperature, wherever it is drawn -
//! and the graphics slot 3 - every adapter's temperature and fan on a chart
//! they share with other devices' sensors. The drives have none of their
//! own: two slots are left and a machine may have any number of drives.

use hwcockpit_ipc::SystemInfo;

use super::history::MAX_LINES;

/// The processor's slot: its package temperature, wherever it is drawn.
pub(crate) const PROCESSOR_SLOT: usize = 1;

/// The graphics' slot.
pub(crate) const GRAPHICS_SLOT: usize = 3;

/// The slot a picture of one line draws a sensor in that no device holds:
/// the first no device has taken, worked out so that moving a device's slot
/// cannot leave this pointing at it.
pub(crate) const UNFIXED_SLOT: usize = {
    let mut slot = 1;
    while slot == PROCESSOR_SLOT || slot == GRAPHICS_SLOT {
        slot += 1;
    }
    slot
};

/// Which sensors are drawn in a device's slot, from what `system.info`
/// names, in the order the service lists them: of two
/// adapters on one chart the first takes the slot. Empty before
/// `system.info` has answered.
pub(crate) fn fixed_slots(info: Option<&SystemInfo>) -> Vec<(String, usize)> {
    let Some(info) = info else {
        return Vec::new();
    };
    let adapters: Vec<[Option<&str>; 2]> = info
        .graphics
        .iter()
        .map(|adapter| {
            [
                adapter.sensors.temperature.as_deref(),
                adapter.sensors.fan_speed.as_deref(),
            ]
        })
        .collect();
    fixed_of(
        info.processor
            .as_ref()
            .map(|processor| processor.sensor.as_str()),
        &adapters,
    )
}

/// The same from the processor's sensor and each adapter's temperature and
/// fan.
fn fixed_of(processor: Option<&str>, adapters: &[[Option<&str>; 2]]) -> Vec<(String, usize)> {
    let mut fixed: Vec<(String, usize)> = Vec::new();
    if let Some(sensor) = processor {
        fixed.push((sensor.to_owned(), PROCESSOR_SLOT));
    }
    for id in adapters.iter().flatten().flatten() {
        if !fixed.iter().any(|(held, _)| held == id) {
            fixed.push(((*id).to_owned(), GRAPHICS_SLOT));
        }
    }
    fixed
}

/// The slot a picture of this one sensor draws it in: its device's, or else
/// the first no device holds.
pub(crate) fn alone_slot(id: Option<&str>, fixed: &[(String, usize)]) -> usize {
    id.and_then(|id| fixed.iter().find(|(held, _)| held == id))
        .map_or(UNFIXED_SLOT, |(_, slot)| *slot)
}

const _: () = assert!(UNFIXED_SLOT >= 1 && UNFIXED_SLOT <= MAX_LINES);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_devices_slots_are_three_different_ones_inside_the_palette() {
        let slots = [PROCESSOR_SLOT, GRAPHICS_SLOT, UNFIXED_SLOT];
        assert!(slots[0] != slots[1] && slots[1] != slots[2] && slots[0] != slots[2]);
        assert!(slots.iter().all(|slot| (1..=MAX_LINES).contains(slot)));
        assert_eq!(fixed_slots(None).len(), 0);
    }

    #[test]
    fn put_the_processor_first_and_each_adapter_s_temperature_and_fan_in_the_graphics_slot() {
        // A card with a temperature and a fan, then graphics in a processor
        // with neither: its load is on no history chart and is not named.
        let fixed = fixed_of(
            Some("cpu/0/temp/package"),
            &[
                [Some("gpu/nvidia/0/temp"), Some("gpu/nvidia/0/fan")],
                [None, None],
            ],
        );
        assert_eq!(
            fixed,
            [
                ("cpu/0/temp/package".to_owned(), PROCESSOR_SLOT),
                ("gpu/nvidia/0/temp".to_owned(), GRAPHICS_SLOT),
                ("gpu/nvidia/0/fan".to_owned(), GRAPHICS_SLOT),
            ]
        );
    }

    #[test]
    fn a_picture_of_one_line_takes_the_device_s_slot_and_never_a_device_s_for_another() {
        let fixed = vec![
            ("cpu/0/temp/package".to_owned(), PROCESSOR_SLOT),
            ("gpu/nvidia/0/temp".to_owned(), GRAPHICS_SLOT),
        ];
        assert_eq!(
            alone_slot(Some("cpu/0/temp/package"), &fixed),
            PROCESSOR_SLOT
        );
        assert_eq!(alone_slot(Some("gpu/nvidia/0/temp"), &fixed), GRAPHICS_SLOT);
        for id in [Some("nvme/0/temp"), Some("lpc/nct6798d/temp/0"), None] {
            assert_eq!(alone_slot(id, &fixed), UNFIXED_SLOT);
        }
    }
}
