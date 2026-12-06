// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The glyph before a group's name in the sensors' table (asked for on
//! 2026-11-21): a device's in the accent, at 16 px, and a kind's in the
//! label's `ink_dim`, at 14 px - in the tree (`tree_grid.rs`) and in the
//! flat groupings by kind and by device (`table.rs`). A sensor's row has
//! none. The favourites' group, which only the tree has, carries the
//! outlined star ([`FAVOURITES`], decided on 2026-11-21) at a device's size
//! and in its accent, the level it stands on; the filled star stays the
//! mark of a favourite's row.
//!
//! # Which glyph
//!
//! - **A device** by the class its prefix names: the side bar's glyph of
//!   the page that shows it (`Page::mark` in `shell/route.rs`); a chip on
//!   the board - the Super I/O, the embedded controller, the made-up board
//!   of a service without hardware - the board with its slots (decided on
//!   2026-11-21: the sensors page's chip outline, which the side bar keeps,
//!   looked like the processor's at 16 px), these classes having no page of
//!   their own; a USB cooler or fan controller and a notebook's fans read
//!   through its firmware the speed's gauge; the readings a program hands
//!   in, the link; the custom sensors the curves' glyph. A class this build
//!   does not know has none.
//! - **A kind** by its word in the catalogue (`kind_label`): every kind the
//!   catalogue has a word for has a glyph, the current the plug and the flow
//!   the drop (decided on 2026-11-21). A kind this build does not know has
//!   none.
//!
//! # How it is drawn
//!
//! Decorative: the words beside it name the group, and a picture adds
//! nothing to what a screen reader is told (`icons::paint` paints, and
//! tells nothing). Its room is kept where a group has no glyph, so that the
//! names of one level begin at one edge.

use egui::{Color32, Rect, Ui, pos2, vec2};

use crate::look::SPACE;
use crate::shell::icons::{self, Icon};

/// How large a device's glyph is drawn.
pub(crate) const DEVICE: f32 = 16.0;

/// How large a kind's glyph is drawn.
pub(crate) const KIND: f32 = 14.0;

/// The gap between a glyph and the name after it.
pub(crate) const GAP: f32 = SPACE[1];

/// The key the custom sensors are gathered under, which stands in for a
/// device's prefix (`device_head` in `list.rs`).
pub(crate) const CUSTOM: &str = "custom";

/// The glyph of the favourites' group: the star outlined.
pub(crate) const FAVOURITES: Icon = Icon::Star;

/// The glyph of a device, by its prefix - `lpc/nct6779d`, `cpu/0`,
/// `hid/kraken-x/0` -, or of the custom sensors by [`CUSTOM`]; none for a
/// class this build does not know.
pub(crate) fn of_device(prefix: &str) -> Option<Icon> {
    match prefix.split('/').next().unwrap_or_default() {
        "cpu" => Some(Icon::Processor),
        "gpu" => Some(Icon::Graphics),
        "memory" => Some(Icon::Memory),
        "storage" => Some(Icon::Drives),
        "network" => Some(Icon::Network),
        "battery" => Some(Icon::Battery),
        // A chip on the board: the Super I/O, the embedded controller, the
        // made-up board of a service without hardware.
        "lpc" | "ec" | "mock" => Some(Icon::Board),
        // A USB cooler or fan controller; a notebook's fans, read through
        // its firmware.
        "hid" | "acpi" => Some(Icon::Speed),
        // The readings a program hands in over the pipe. Not the tree's
        // chevron (`Branch`), which stands just before it.
        "ext" => Some(Icon::Connected),
        CUSTOM => Some(Icon::Curves),
        _ => None,
    }
}

/// The glyph of a kind, by its word in the protocol; none for a kind this
/// build does not know.
pub(crate) fn of_kind(kind: &str) -> Option<Icon> {
    match kind {
        "temperature" => Some(Icon::Temperature),
        "speed" => Some(Icon::Speed),
        "load" => Some(Icon::Load),
        "voltage" => Some(Icon::Voltage),
        "power" => Some(Icon::Power),
        "clock" => Some(Icon::Clock),
        "throughput" => Some(Icon::Throughput),
        "data" => Some(Icon::Data),
        "signal" => Some(Icon::Signal),
        "level" => Some(Icon::Level),
        "energy" => Some(Icon::Energy),
        "duration" => Some(Icon::Duration),
        "count" => Some(Icon::Count),
        "current" => Some(Icon::Plug),
        "flow" => Some(Icon::Drop),
        _ => None,
    }
}

/// Paints a group's glyph from `left`, `side` on a side, its middle on
/// `middle` - the middle of the name's line box -, in `tint`; nothing where
/// the group has none. Says where the name after it begins: past the
/// glyph's room and [`GAP`], whether a glyph was painted or not.
pub(crate) fn paint(
    ui: &Ui,
    glyph: Option<Icon>,
    left: f32,
    middle: f32,
    side: f32,
    tint: Color32,
) -> f32 {
    if let Some(glyph) = glyph {
        icons::paint(
            ui,
            glyph,
            Rect::from_min_size(pos2(left, middle - side / 2.0), vec2(side, side)),
            tint,
        );
    }
    left + side + GAP
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every kind the kind switches can name - every kind the catalogue has
    /// a word for, in their order (`ORDER` in `list.rs`) - has a glyph, the
    /// current the plug and the flow the drop (decided on 2026-11-21), and
    /// none is another's.
    #[test]
    fn every_kind_the_switches_name_has_a_glyph_of_its_own() {
        let kinds = [
            ("temperature", Icon::Temperature),
            ("speed", Icon::Speed),
            ("load", Icon::Load),
            ("voltage", Icon::Voltage),
            ("power", Icon::Power),
            ("clock", Icon::Clock),
            ("throughput", Icon::Throughput),
            ("data", Icon::Data),
            ("signal", Icon::Signal),
            ("current", Icon::Plug),
            ("flow", Icon::Drop),
            ("level", Icon::Level),
            ("energy", Icon::Energy),
            ("duration", Icon::Duration),
            ("count", Icon::Count),
        ];
        for (kind, glyph) in kinds {
            assert_eq!(of_kind(kind), Some(glyph), "{kind}");
        }
        for (at, (_, glyph)) in kinds.iter().enumerate() {
            assert!(
                kinds.iter().skip(at + 1).all(|(_, other)| other != glyph),
                "{glyph:?} twice"
            );
        }
        let without: Vec<&str> = super::super::list::ORDER
            .into_iter()
            .filter(|kind| of_kind(kind).is_none())
            .collect();
        assert_eq!(without, Vec::<&str>::new());
        assert_eq!(
            super::super::list::ORDER.len(),
            kinds.len(),
            "a kind of the catalogue missing here"
        );
        assert_eq!(of_kind("flux"), None);
    }

    /// A chip on the board - the Super I/O, the embedded controller, the
    /// made-up board - has the board with its slots, which is neither the
    /// processor's glyph nor the sensors page's chip outline the side bar
    /// keeps (decided on 2026-11-21).
    #[test]
    fn a_chip_on_the_board_has_the_board_and_not_the_processor_s_glyph() {
        use crate::shell::route::Page;
        use crate::words::Speech;
        use crate::words::locale::Locale;
        for prefix in ["lpc/nct6779d", "ec/asus", "mock/fan"] {
            assert_eq!(of_device(prefix), Some(Icon::Board), "{prefix}");
            assert_ne!(of_device(prefix), of_device("cpu/0"), "{prefix}");
        }
        let speech = Speech::new(Locale::restore(Some("de"), None, "de-DE"));
        let (sensors, _) = Page::Sensors.mark(&*speech, 1);
        assert_eq!(sensors, Icon::Sensor);
        assert_ne!(of_device("lpc/nct6779d"), Some(sensors));
    }

    /// The favourites' group has the star outlined, which no device and no
    /// kind has, and not the filled star of a favourite's row.
    #[test]
    fn the_favourites_have_the_outlined_star_which_no_device_or_kind_has() {
        assert_eq!(FAVOURITES, Icon::Star);
        assert_ne!(FAVOURITES, Icon::Starred);
        for kind in super::super::list::ORDER {
            assert_ne!(of_kind(kind), Some(FAVOURITES), "{kind}");
        }
        for prefix in ["cpu/0", "lpc/nct6779d", "hid/kraken-x/0", "ext/x", CUSTOM] {
            assert_ne!(of_device(prefix), Some(FAVOURITES), "{prefix}");
        }
    }

    /// Each device class has the side bar's glyph of its page, and the
    /// devices outside them the glyph that says what they are.
    #[test]
    fn each_device_class_has_the_glyph_of_its_page() {
        let devices = [
            ("cpu/0", Some(Icon::Processor)),
            ("gpu/intel/0", Some(Icon::Graphics)),
            ("gpu/nvidia/0", Some(Icon::Graphics)),
            ("gpu/amd/0", Some(Icon::Graphics)),
            ("memory/0", Some(Icon::Memory)),
            ("memory/dimm-0", Some(Icon::Memory)),
            ("storage/1", Some(Icon::Drives)),
            ("network/0", Some(Icon::Network)),
            ("battery/0", Some(Icon::Battery)),
            ("lpc/nct6779d", Some(Icon::Board)),
            ("ec/asus", Some(Icon::Board)),
            ("mock/fan", Some(Icon::Board)),
            ("hid/kraken-x/0", Some(Icon::Speed)),
            ("acpi/asus", Some(Icon::Speed)),
            ("ext/wasser-bruecke", Some(Icon::Connected)),
            (CUSTOM, Some(Icon::Curves)),
            ("psu/0", None),
            ("", None),
        ];
        for (prefix, glyph) in devices {
            assert_eq!(of_device(prefix), glyph, "{prefix}");
        }
    }

    /// The six hardware pages' devices have the very glyph the side bar
    /// draws for the page. A chip on the board has no page of its own - the
    /// sensors page shows every device - and its board is not the sensors
    /// page's glyph (`a_chip_on_the_board_has_the_board_and_not_the_processor_s_glyph`).
    #[test]
    fn a_hardware_page_s_device_has_the_side_bar_s_glyph() {
        use crate::shell::route::Page;
        use crate::words::Speech;
        use crate::words::locale::Locale;
        let speech = Speech::new(Locale::restore(Some("de"), None, "de-DE"));
        let pages = [
            ("cpu/0", Page::Processor),
            ("gpu/nvidia/0", Page::Graphics(0)),
            ("memory/0", Page::Memory),
            ("storage/0", Page::Drives),
            ("network/0", Page::Network),
            ("battery/0", Page::Battery),
        ];
        for (prefix, page) in pages {
            let (glyph, _) = page.mark(&*speech, 1);
            assert_eq!(of_device(prefix), Some(glyph), "{prefix}");
        }
    }
}
