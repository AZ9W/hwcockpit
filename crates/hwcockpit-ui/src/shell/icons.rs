// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The window's glyphs, each as its paths, and the application's emblem.
//!
//! Each glyph is written out as an SVG - a 24 by 24
//! box, a stroke of 1.8 with round ends and joins, a part either stroked or
//! filled - in white, handed to egui's SVG loader once ([`install`]), and
//! painted tinted in the colour its place asks for ([`paint`]). White times
//! the tint is the tint, and the edges keep the coverage resvg gave them, so
//! one texture per glyph and size serves every colour.
//!
//! Only the glyphs the frame draws so far are here; the pages bring theirs.

use std::fmt::Write as _;

use egui::{Color32, Image, Rect};

/// A glyph of the window's, by its name.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Icon {
    Overview,
    Sensor,
    Events,
    Processor,
    Graphics,
    Memory,
    Drives,
    Network,
    Wireless,
    Battery,
    Curves,
    Control,
    Service,
    Command,
    Settings,
    Info,
    Search,
    Connected,
    Disconnected,
    Warning,
    Emergency,
    Check,
    Waiting,
    Strip,
    Sun,
    Moon,
    Display,
    Minimise,
    Maximise,
    Restore,
    Close,
    Fold,
    Unfold,
    Shield,
    Temperature,
    Speed,
    Voltage,
    Load,
    Clock,
    Power,
    Throughput,
    Data,
    Done,
    Failed,
    Absent,
    Plus,
    Minus,
    Star,
    Starred,
    Shown,
    Hidden,
    Branch,
    /// A bin: what takes something off (`trash`).
    Trash,
    /// The three dots of a menu's button (`more`).
    More,
    /// A ring with its middle filled: happening now (`measuring`).
    Measuring,
    /// Four bars rising to the right: a signal's strength (`signal`).
    Signal,
    /// A container filled to below its middle: how full something is
    /// (`level`).
    Level,
    /// A ring with a bolt in it: energy stored or spent, apart from the
    /// voltage's bolt alone and the battery (`energy`).
    Energy,
    /// An hourglass with its sand run down: a duration (`duration`).
    Duration,
    /// A hash sign: a count (`count`).
    Count,
    /// A plug with its two prongs and its cable: an electric current
    /// (`plug`).
    Plug,
    /// A drop: a liquid's flow (`drop`).
    Drop,
    /// A circuit board with a socket and slots: a chip on the board - the
    /// Super I/O, the embedded controller -, apart from the processor's
    /// square among its pins (`board`).
    Board,
}

/// Every glyph, for [`install`].
const ALL: [Icon; 63] = [
    Icon::Overview,
    Icon::Sensor,
    Icon::Events,
    Icon::Processor,
    Icon::Graphics,
    Icon::Memory,
    Icon::Drives,
    Icon::Network,
    Icon::Wireless,
    Icon::Battery,
    Icon::Curves,
    Icon::Control,
    Icon::Service,
    Icon::Command,
    Icon::Settings,
    Icon::Info,
    Icon::Search,
    Icon::Connected,
    Icon::Disconnected,
    Icon::Warning,
    Icon::Emergency,
    Icon::Check,
    Icon::Waiting,
    Icon::Strip,
    Icon::Sun,
    Icon::Moon,
    Icon::Display,
    Icon::Minimise,
    Icon::Maximise,
    Icon::Restore,
    Icon::Close,
    Icon::Fold,
    Icon::Unfold,
    Icon::Shield,
    Icon::Temperature,
    Icon::Speed,
    Icon::Voltage,
    Icon::Load,
    Icon::Clock,
    Icon::Power,
    Icon::Throughput,
    Icon::Data,
    Icon::Done,
    Icon::Failed,
    Icon::Absent,
    Icon::Plus,
    Icon::Minus,
    Icon::Star,
    Icon::Starred,
    Icon::Shown,
    Icon::Hidden,
    Icon::Branch,
    Icon::Trash,
    Icon::More,
    Icon::Measuring,
    Icon::Signal,
    Icon::Level,
    Icon::Energy,
    Icon::Duration,
    Icon::Count,
    Icon::Plug,
    Icon::Drop,
    Icon::Board,
];

/// One part of a glyph: a path, stroked unless it is filled.
struct Part {
    d: &'static str,
    solid: bool,
}

/// A stroked part. A macro and not a function, so that the lists of parts
/// stay constants the compiler can hand out as `'static`.
macro_rules! line {
    ($d:expr $(,)?) => {
        Part {
            d: $d,
            solid: false,
        }
    };
}

/// A filled part.
macro_rules! solid {
    ($d:expr $(,)?) => {
        Part { d: $d, solid: true }
    };
}

/// The application's emblem at 16 px, the drawing the header shows.
const EMBLEM: &[u8] = include_bytes!("../../icons/source/hwcockpit-instrument-16.svg");

/// Where the emblem is found by the loader.
const EMBLEM_URI: &str = "bytes://hwcockpit/emblem-16.svg";

/// The emblem for 48 px and up, which the start screen shows.
const EMBLEM_LARGE: &[u8] = include_bytes!("../../icons/source/hwcockpit-instrument.svg");

/// Where the large emblem is found by the loader.
const EMBLEM_LARGE_URI: &str = "bytes://hwcockpit/emblem-64.svg";

impl Icon {
    /// Its name, which is also its address for the loader.
    const fn name(self) -> &'static str {
        match self {
            Self::Overview => "overview",
            Self::Sensor => "sensor",
            Self::Events => "events",
            Self::Processor => "processor",
            Self::Graphics => "graphics",
            Self::Memory => "memory",
            Self::Drives => "drives",
            Self::Network => "network",
            Self::Wireless => "wireless",
            Self::Battery => "battery",
            Self::Curves => "curves",
            Self::Control => "control",
            Self::Service => "service",
            Self::Command => "command",
            Self::Settings => "settings",
            Self::Info => "info",
            Self::Search => "search",
            Self::Connected => "connected",
            Self::Disconnected => "disconnected",
            Self::Warning => "warning",
            Self::Emergency => "emergency",
            Self::Check => "check",
            Self::Waiting => "waiting",
            Self::Strip => "strip",
            Self::Sun => "sun",
            Self::Moon => "moon",
            Self::Display => "display",
            Self::Minimise => "minimise",
            Self::Maximise => "maximise",
            Self::Restore => "restore",
            Self::Close => "close",
            Self::Fold => "fold",
            Self::Unfold => "unfold",
            Self::Shield => "shield",
            Self::Temperature => "temperature",
            Self::Speed => "speed",
            Self::Voltage => "voltage",
            Self::Load => "load",
            Self::Clock => "clock",
            Self::Power => "power",
            Self::Throughput => "throughput",
            Self::Data => "data",
            Self::Done => "done",
            Self::Failed => "failed",
            Self::Absent => "absent",
            Self::Plus => "plus",
            Self::Trash => "trash",
            Self::Minus => "minus",
            Self::Star => "star",
            Self::Starred => "starred",
            Self::Shown => "shown",
            Self::Hidden => "hidden",
            Self::Branch => "branch",
            Self::More => "more",
            Self::Measuring => "measuring",
            Self::Signal => "signal",
            Self::Level => "level",
            Self::Energy => "energy",
            Self::Duration => "duration",
            Self::Count => "count",
            Self::Plug => "plug",
            Self::Drop => "drop",
            Self::Board => "board",
        }
    }

    /// Its parts, in the order they are drawn.
    #[expect(
        clippy::too_many_lines,
        reason = "one arm a glyph, as long as the list of glyphs"
    )]
    fn parts(self) -> &'static [Part] {
        const CIRCLE: &str = "M12 3.5a8.5 8.5 0 1 0 0 17 8.5 8.5 0 1 0 0-17Z";
        match self {
            Self::Overview => &[
                line!(
                    "M5.5 4h3.5a1.5 1.5 0 0 1 1.5 1.5v3.5a1.5 1.5 0 0 1-1.5 1.5h-3.5a1.5 1.5 0 0 1-1.5-1.5v-3.5a1.5 1.5 0 0 1 1.5-1.5Z",
                ),
                line!(
                    "M15 4h3.5a1.5 1.5 0 0 1 1.5 1.5v3.5a1.5 1.5 0 0 1-1.5 1.5h-3.5a1.5 1.5 0 0 1-1.5-1.5v-3.5a1.5 1.5 0 0 1 1.5-1.5Z",
                ),
                line!(
                    "M5.5 13.5h3.5a1.5 1.5 0 0 1 1.5 1.5v3.5a1.5 1.5 0 0 1-1.5 1.5h-3.5a1.5 1.5 0 0 1-1.5-1.5v-3.5a1.5 1.5 0 0 1 1.5-1.5Z",
                ),
                line!(
                    "M15 13.5h3.5a1.5 1.5 0 0 1 1.5 1.5v3.5a1.5 1.5 0 0 1-1.5 1.5h-3.5a1.5 1.5 0 0 1-1.5-1.5v-3.5a1.5 1.5 0 0 1 1.5-1.5Z",
                ),
            ],
            Self::Sensor => &[
                line!("M7.5 7.5h9v9h-9Z"),
                line!(
                    "M10 3.6v3.9M14 3.6v3.9M10 16.5v3.9M14 16.5v3.9M3.6 10h3.9M3.6 14h3.9M16.5 10h3.9M16.5 14h3.9",
                ),
            ],
            Self::Events => &[
                line!("M7 16.4V11a5 5 0 0 1 10 0v5.4"),
                line!("M4.9 16.4h14.2"),
                line!("M10.1 19a2 2 0 0 0 3.8 0"),
                line!("M12 6V4.3"),
            ],
            Self::Processor => &[
                line!(
                    "M8.5 7h7a1.5 1.5 0 0 1 1.5 1.5v7a1.5 1.5 0 0 1-1.5 1.5h-7a1.5 1.5 0 0 1-1.5-1.5v-7a1.5 1.5 0 0 1 1.5-1.5Z",
                ),
                line!(
                    "M10 3.5V7M14 3.5V7M10 17v3.5M14 17v3.5M3.5 10H7M3.5 14H7M17 10h3.5M17 14h3.5"
                ),
                solid!("M10.5 10.5h3v3h-3Z"),
            ],
            Self::Graphics => &[
                line!(
                    "M4.5 6h15a1.5 1.5 0 0 1 1.5 1.5v8a1.5 1.5 0 0 1-1.5 1.5h-15A1.5 1.5 0 0 1 3 15.5v-8A1.5 1.5 0 0 1 4.5 6Z",
                ),
                line!("M7 17v3M10.5 17v3M14 17v3"),
                solid!("M6.5 9h5v5h-5Z"),
                line!("M14.5 9.5h3M14.5 12.5h3"),
            ],
            Self::Memory => &[
                line!("M4 6.5h16a1 1 0 0 1 1 1v7a1 1 0 0 1-1 1H4a1 1 0 0 1-1-1v-7a1 1 0 0 1 1-1Z"),
                solid!("M5.5 9h5v4h-5ZM13.5 9h5v4h-5Z"),
                line!("M6 15.5v2.4M9.5 15.5v2.4M14.5 15.5v2.4M18 15.5v2.4"),
            ],
            Self::Drives => &[
                line!(
                    "M4.5 4.5h15a1.5 1.5 0 0 1 1.5 1.5v3.5a1.5 1.5 0 0 1-1.5 1.5h-15A1.5 1.5 0 0 1 3 9.5V6a1.5 1.5 0 0 1 1.5-1.5Z",
                ),
                line!(
                    "M4.5 13h15a1.5 1.5 0 0 1 1.5 1.5V18a1.5 1.5 0 0 1-1.5 1.5h-15A1.5 1.5 0 0 1 3 18v-3.5A1.5 1.5 0 0 1 4.5 13Z",
                ),
                solid!("M6.3 6.65a1.1 1.1 0 1 0 0 2.2 1.1 1.1 0 1 0 0-2.2Z"),
                solid!("M6.3 15.15a1.1 1.1 0 1 0 0 2.2 1.1 1.1 0 1 0 0-2.2Z"),
            ],
            Self::Network => &[
                line!("M12 7.6v4.8"),
                line!("M5.8 16.2v-2a1.8 1.8 0 0 1 1.8-1.8h8.8a1.8 1.8 0 0 1 1.8 1.8v2"),
                solid!("M12 3a2.3 2.3 0 1 0 0 4.6 2.3 2.3 0 1 0 0-4.6Z"),
                solid!("M5.8 16.2a2.3 2.3 0 1 0 0 4.6 2.3 2.3 0 1 0 0-4.6Z"),
                solid!("M18.2 16.2a2.3 2.3 0 1 0 0 4.6 2.3 2.3 0 1 0 0-4.6Z"),
            ],
            // Three arcs over a dot: what a wireless network looks like
            // wherever one is drawn, and the one glyph on this page that
            // is about the air and not about a device.
            Self::Wireless => &[
                line!("M2.7 8.1a13.1 13.1 0 0 1 18.6 0"),
                line!("M5.9 11.6a8.6 8.6 0 0 1 12.2 0"),
                line!("M9 15.1a4.2 4.2 0 0 1 6 0"),
                solid!("M12 17.4a1.3 1.3 0 1 0 0 2.6 1.3 1.3 0 1 0 0-2.6Z"),
            ],
            Self::Battery => &[
                line!(
                    "M5 7.5h12.5a1.5 1.5 0 0 1 1.5 1.5v6a1.5 1.5 0 0 1-1.5 1.5H5A1.5 1.5 0 0 1 3.5 15V9A1.5 1.5 0 0 1 5 7.5Z",
                ),
                line!("M21.5 10.5v3"),
                solid!("M6 10h6.5v4H6Z"),
            ],
            Self::Curves => &[line!("M3.5 18.5h3c4 0 5-12 9-12h5")],
            Self::Control => &[
                line!("M3.5 8.5h17"),
                line!("M3.5 15.5h17"),
                solid!("M9 6.3a2.2 2.2 0 1 0 0 4.4 2.2 2.2 0 1 0 0-4.4Z"),
                solid!("M15 13.3a2.2 2.2 0 1 0 0 4.4 2.2 2.2 0 1 0 0-4.4Z"),
            ],
            Self::Service => &[line!("M3.5 12.5h3.6l2.3-6.5 4.4 12 2.3-5.5h4.4")],
            // The chevron, which the sensors' tree turns down while a group
            // is open (ADR-0194).
            Self::Command | Self::Branch => &[line!("M9.5 6.5 15 12l-5.5 5.5")],
            Self::Settings => &[
                line!("M12 8.8a3.2 3.2 0 1 0 0 6.4 3.2 3.2 0 1 0 0-6.4Z"),
                line!(
                    "M12 3.5V6M12 18v2.5M3.5 12H6M18 12h2.5M6 6l1.8 1.8M16.2 16.2 18 18M18 6l-1.8 1.8M7.8 16.2 6 18",
                ),
            ],
            Self::Info => &[
                line!(CIRCLE),
                line!("M12 11.2v5.3"),
                solid!("M12 6.8a1 1 0 1 0 0 2 1 1 0 1 0 0-2Z"),
            ],
            Self::Search => &[
                line!("M10.5 4a6.5 6.5 0 1 0 0 13 6.5 6.5 0 1 0 0-13Z"),
                line!("M15.3 15.3 20 20"),
            ],
            Self::Connected => &[
                line!("M9 15.5H7a3.5 3.5 0 1 1 0-7h2"),
                line!("M15 8.5h2a3.5 3.5 0 1 1 0 7h-2"),
                line!("M8.5 12h7"),
            ],
            Self::Disconnected => &[
                line!("M9 15.5H7a3.5 3.5 0 1 1 0-7h2"),
                line!("M15 8.5h2a3.5 3.5 0 1 1 0 7h-2"),
                line!("M8.5 12h1.6"),
                line!("M13.9 12h1.6"),
            ],
            Self::Warning => &[
                line!("M12 4.3 2.9 20.2h18.2L12 4.3Z"),
                line!("M12 10.2v4.1"),
                solid!("M12 16.6a1 1 0 1 0 0 2 1 1 0 1 0 0-2Z"),
            ],
            Self::Emergency => &[
                line!("M8.7 3.5h6.6l5.2 5.2v6.6l-5.2 5.2H8.7l-5.2-5.2V8.7l5.2-5.2Z"),
                line!("M12 8v5.2"),
                solid!("M12 15.9a1 1 0 1 0 0 2 1 1 0 1 0 0-2Z"),
            ],
            Self::Check => &[line!("M5.5 12.6 9.8 16.8 18.5 7.4")],
            Self::Waiting => &[line!(CIRCLE)],
            Self::Measuring => &[
                line!(CIRCLE),
                solid!("M12 9.1a2.9 2.9 0 1 0 0 5.8 2.9 2.9 0 1 0 0-5.8Z"),
            ],
            Self::Strip => &[
                line!(
                    "M4.5 4.5h15a1.5 1.5 0 0 1 1.5 1.5v12a1.5 1.5 0 0 1-1.5 1.5h-15A1.5 1.5 0 0 1 3 18V6a1.5 1.5 0 0 1 1.5-1.5Z",
                ),
                line!("M3 14.5h18"),
            ],
            Self::Sun => &[
                solid!("M12 8.2a3.8 3.8 0 1 0 0 7.6 3.8 3.8 0 1 0 0-7.6Z"),
                line!(
                    "M12 3v2.6M12 18.4v2.6M3 12h2.6M18.4 12h2.6M5.6 5.6 7.5 7.5M16.5 16.5 18.4 18.4M18.4 5.6 16.5 7.5M7.5 16.5 5.6 18.4",
                ),
            ],
            Self::Moon => &[line!(
                "M12 3.2a6.4 6.4 0 0 0 8.8 8.8 8.8 8.8 0 1 1-8.8-8.8Z"
            )],
            Self::Display => &[
                line!(
                    "M4.5 4h15a1.5 1.5 0 0 1 1.5 1.5v8a1.5 1.5 0 0 1-1.5 1.5h-15A1.5 1.5 0 0 1 3 13.5v-8A1.5 1.5 0 0 1 4.5 4Z",
                ),
                line!("M12 15v3.4M8.3 18.4h7.4"),
            ],
            Self::Minimise => &[line!("M4.5 12h15")],
            Self::Maximise => &[line!(
                "M6.5 5h11a1.5 1.5 0 0 1 1.5 1.5v11a1.5 1.5 0 0 1-1.5 1.5h-11A1.5 1.5 0 0 1 5 17.5v-11A1.5 1.5 0 0 1 6.5 5Z",
            )],
            Self::Restore => &[
                line!(
                    "M6 8.5h8.5a1.5 1.5 0 0 1 1.5 1.5v8.5a1.5 1.5 0 0 1-1.5 1.5H6A1.5 1.5 0 0 1 4.5 18.5V10A1.5 1.5 0 0 1 6 8.5Z",
                ),
                line!("M8.5 5h8a3 3 0 0 1 3 3v8"),
            ],
            Self::Close => &[line!("M5 5l14 14M19 5 5 19")],
            Self::Fold => &[
                line!("M11.5 6.5 6 12l5.5 5.5"),
                line!("M18 6.5 12.5 12l5.5 5.5"),
            ],
            Self::Unfold => &[
                line!("M12.5 6.5 18 12l-5.5 5.5"),
                line!("M6 6.5 11.5 12 6 17.5"),
            ],
            Self::Shield => &[
                line!(
                    "M12 2.4 20.1 5.25v6.15c0 4.8-3.3 8.4-8.1 10.2-4.8-1.8-8.1-5.4-8.1-10.2V5.25L12 2.4Z"
                ),
                line!("M8.85 12.15 11.1 14.55l4.2-4.8"),
            ],
            Self::Temperature => &[
                line!("M14 13.8V5.5a2 2 0 0 0-4 0v8.3a3.6 3.6 0 1 0 4 0Z"),
                solid!("M12 15a1.8 1.8 0 1 0 0 3.6 1.8 1.8 0 1 0 0-3.6Z"),
            ],
            Self::Speed => &[
                line!("M4.5 17.5a7.5 7.5 0 1 1 15 0"),
                line!("M12 17.5 16.2 12"),
                solid!("M12 16.1a1.4 1.4 0 1 0 0 2.8 1.4 1.4 0 1 0 0-2.8Z"),
            ],
            Self::Voltage => &[line!("M13.6 3 6.6 13.5H11L10.4 21l7-10.5H13z")],
            Self::Load => &[
                line!("M4 9.5h16a2.5 2.5 0 0 1 0 5H4a2.5 2.5 0 0 1 0-5Z"),
                solid!("M4 9.5h5.5v5H4a2.5 2.5 0 0 1 0-5Z"),
            ],
            Self::Clock => &[line!(CIRCLE), line!("M12 7.2v5.1l3.4 2")],
            Self::Power => &[line!("M7.9 6.7a7 7 0 1 0 8.2 0"), line!("M12 3.4v7.8")],
            Self::Throughput => &[
                line!("M8 20V4.8"),
                line!("M4.6 8.2 8 4.8l3.4 3.4"),
                line!("M16 4v15.2"),
                line!("M12.6 15.8 16 19.2l3.4-3.4"),
            ],
            Self::Data => &[
                line!("M4.5 6.5c0-1.7 3.4-3 7.5-3s7.5 1.3 7.5 3-3.4 3-7.5 3-7.5-1.3-7.5-3Z"),
                line!("M4.5 6.5v11c0 1.7 3.4 3 7.5 3s7.5-1.3 7.5-3v-11"),
                line!("M4.5 12c0 1.7 3.4 3 7.5 3s7.5-1.3 7.5-3"),
            ],
            Self::Done => &[line!(CIRCLE), line!("M8.1 12.3 10.8 15 16 9.3")],
            Self::Failed => &[line!(CIRCLE), line!("M8.9 8.9l6.2 6.2M15.1 8.9l-6.2 6.2")],
            // A ring with a stroke through it: nothing there.
            Self::Absent => &[line!(CIRCLE), line!("M8.4 12h7.2")],
            Self::Plus => &[line!("M6 12h12"), line!("M12 6v12")],
            Self::Trash => &[
                line!("M4.5 6.5h15"),
                line!("M9.5 6.5V4.5h5v2"),
                line!("M6.5 6.5l.9 12.6a1.5 1.5 0 0 0 1.5 1.4h6.2a1.5 1.5 0 0 0 1.5-1.4l.9-12.6"),
                line!("M10 10.5v6M14 10.5v6"),
            ],
            Self::More => &[
                solid!("M6 10.6a1.4 1.4 0 1 0 0 2.8 1.4 1.4 0 1 0 0-2.8Z"),
                solid!("M12 10.6a1.4 1.4 0 1 0 0 2.8 1.4 1.4 0 1 0 0-2.8Z"),
                solid!("M18 10.6a1.4 1.4 0 1 0 0 2.8 1.4 1.4 0 1 0 0-2.8Z"),
            ],
            Self::Minus => &[line!("M6 12h12")],
            // A star, outlined: a sensor that is not a favourite; filled:
            // one that is.
            Self::Star => &[line!(
                "M12 3.6l2.6 5.3 5.8.8-4.2 4.1 1 5.8L12 16.9l-5.2 2.7 1-5.8-4.2-4.1 5.8-.8L12 3.6Z"
            )],
            Self::Starred => &[solid!(
                "M12 3.6l2.6 5.3 5.8.8-4.2 4.1 1 5.8L12 16.9l-5.2 2.7 1-5.8-4.2-4.1 5.8-.8L12 3.6Z"
            )],
            // An eye with its pupil: the sensor stands in the list; struck
            // through: it has been taken out of it.
            Self::Shown => &[
                line!("M2.8 12c2.2-4 5.4-6 9.2-6s7 2 9.2 6c-2.2 4-5.4 6-9.2 6s-7-2-9.2-6Z"),
                solid!("M12 9.6a2.4 2.4 0 1 0 0 4.8 2.4 2.4 0 1 0 0-4.8Z"),
            ],
            Self::Hidden => &[
                line!("M2.8 12c2.2-4 5.4-6 9.2-6s7 2 9.2 6c-2.2 4-5.4 6-9.2 6s-7-2-9.2-6Z"),
                solid!("M12 9.6a2.4 2.4 0 1 0 0 4.8 2.4 2.4 0 1 0 0-4.8Z"),
                line!("M5 4.5 19 19.5"),
            ],
            Self::Signal => &[line!("M5 19v-3.5M9.7 19v-7M14.3 19v-10.5M19 19V5")],
            Self::Level => &[
                line!(
                    "M8 4h8a2.5 2.5 0 0 1 2.5 2.5v11a2.5 2.5 0 0 1-2.5 2.5H8a2.5 2.5 0 0 1-2.5-2.5v-11A2.5 2.5 0 0 1 8 4Z",
                ),
                solid!("M8 11h8v6.5H8Z"),
            ],
            Self::Energy => &[
                line!("M12 3a9 9 0 1 0 0 18 9 9 0 1 0 0-18Z"),
                solid!("M13.3 5.5 8.2 12.9h3.4l-.9 5.6 5.1-7.4h-3.4l.9-5.6Z"),
            ],
            Self::Duration => &[
                line!("M6.5 4h11M6.5 20h11"),
                line!("M8 4v2.8l4 5.2 4-5.2V4M8 20v-2.8l4-5.2 4 5.2V20"),
                solid!("M10 19.1h4L12 16.3Z"),
            ],
            Self::Count => &[line!(
                "M10 4.5 8.5 19.5M15.5 4.5 14 19.5M5 9.2h14.5M4.5 14.8h14.5"
            )],
            Self::Plug => &[
                line!("M9.5 3v4.5M14.5 3v4.5"),
                line!("M6.5 7.5h11v3a5.5 5.5 0 0 1-11 0Z"),
                line!("M12 16v5"),
            ],
            Self::Drop => &[line!(
                "M12 3.5c-3.2 4-6.5 7.4-6.5 11a6.5 6.5 0 0 0 13 0c0-3.6-3.3-7-6.5-11Z"
            )],
            Self::Board => &[
                line!(
                    "M4.5 3.5h15a1.5 1.5 0 0 1 1.5 1.5v14a1.5 1.5 0 0 1-1.5 1.5h-15A1.5 1.5 0 0 1 3 19V5a1.5 1.5 0 0 1 1.5-1.5Z",
                ),
                line!("M6.5 7h5v5h-5Z"),
                line!("M14.5 7v5M18 7v5"),
                line!("M6.5 16h11.5"),
            ],
        }
    }

    /// The glyph the loader finds at `uri`, for the tests that ask which
    /// glyph a picture is - the window's, which need the made-up service.
    #[cfg(test)]
    #[cfg(feature = "mock")]
    pub(crate) fn at_uri(uri: &str) -> Option<Self> {
        ALL.into_iter().find(|icon| icon.uri() == uri)
    }

    /// Where the loader finds it.
    fn uri(self) -> String {
        format!("bytes://hwcockpit/icon/{}.svg", self.name())
    }

    /// Which way each stroke of the glyph points: -1 to the left, 1 to the
    /// right. A chevron is drawn from its upper end to its tip and on to its
    /// lower end, each stroke beginning with two points in the grid's own
    /// numbers, so the tip is the second point and the stroke points to the
    /// side of the first it lies on (the side bar's fold).
    #[cfg(test)]
    pub(crate) fn pointing(self) -> Vec<f32> {
        self.parts()
            .iter()
            .map(|part| {
                let numbers: Vec<f32> = part
                    .d
                    .split(|c: char| !(c.is_ascii_digit() || c == '.'))
                    .filter_map(|number| number.parse().ok())
                    .collect();
                match numbers.as_slice() {
                    [start, _, tip, ..] => (tip - start).signum(),
                    _ => f32::NAN,
                }
            })
            .collect()
    }

    /// The SVG written for it, in white.
    fn svg(self) -> String {
        let mut svg = String::from(
            r##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="#fff" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round">"##,
        );
        for part in self.parts() {
            let (fill, stroke) = if part.solid {
                ("#fff", "none")
            } else {
                ("none", "#fff")
            };
            let _ = write!(
                svg,
                r#"<path d="{}" fill="{fill}" stroke="{stroke}"/>"#,
                part.d
            );
        }
        svg.push_str("</svg>");
        svg
    }
}

/// Hands every glyph and the emblem to the context's loader, once per
/// context, so that a frame only names them.
pub(crate) fn install(ctx: &egui::Context) {
    for icon in ALL {
        ctx.include_bytes(icon.uri(), icon.svg().into_bytes());
    }
    ctx.include_bytes(EMBLEM_URI, EMBLEM);
    ctx.include_bytes(EMBLEM_LARGE_URI, EMBLEM_LARGE);
}

/// Paints a glyph into a square, in a colour.
///
/// The square is put on whole pixels first: the side bar's glyphs, whose
/// boxes begin at 98.97, 133.27 and 167.56, are drawn from 99, 133 and 168.
pub(crate) fn paint(ui: &egui::Ui, icon: Icon, rect: Rect, colour: Color32) {
    let rect = on_pixels(ui, rect);
    Image::new(icon.uri()).tint(colour).paint_at(ui, rect);
}

/// Paints a glyph turned a quarter clockwise about its middle, as the
/// tree's chevron turns while its group is open.
/// Paints an icon turned clockwise about its middle by `quarter` of a
/// quarter turn - a chevron on its way between closed and open.
pub(crate) fn paint_rotated(ui: &egui::Ui, icon: Icon, rect: Rect, colour: Color32, quarter: f32) {
    let rect = on_pixels(ui, rect);
    let image = Image::new(icon.uri()).tint(colour);
    let image = if quarter > 0.0 {
        image.rotate(
            quarter * std::f32::consts::FRAC_PI_2,
            egui::Vec2::splat(0.5),
        )
    } else {
        image
    };
    image.paint_at(ui, rect);
}

/// Paints the emblem into a square, in its own colours.
pub(crate) fn emblem(ui: &egui::Ui, rect: Rect) {
    let rect = on_pixels(ui, rect);
    Image::new(EMBLEM_URI).paint_at(ui, rect);
}

/// Paints the large emblem into a square, in its own colours.
pub(crate) fn emblem_large(ui: &egui::Ui, rect: Rect) {
    let rect = on_pixels(ui, rect);
    Image::new(EMBLEM_LARGE_URI).paint_at(ui, rect);
}

/// The rectangle moved to the nearest whole pixel, its size kept.
fn on_pixels(ui: &egui::Ui, rect: Rect) -> Rect {
    let ppp = ui.ctx().pixels_per_point();
    let min = (rect.min.to_vec2() * ppp).round() / ppp;
    Rect::from_min_size(min.to_pos2(), rect.size())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every glyph is in the list [`install`] goes through, once.
    #[test]
    fn every_glyph_is_installed_once() {
        let mut names: Vec<&str> = ALL.iter().map(|icon| icon.name()).collect();
        names.sort_unstable();
        names.dedup();
        assert_eq!(names.len(), ALL.len());
    }

    /// The paths of every glyph, each glyph's parts in order, a filled one
    /// marked `true`, written out a second time.
    const PATHS: [(&str, &[(&str, bool)]); 63] = [
        (
            "overview",
            &[
                (
                    "M5.5 4h3.5a1.5 1.5 0 0 1 1.5 1.5v3.5a1.5 1.5 0 0 1-1.5 1.5h-3.5a1.5 1.5 0 0 1-1.5-1.5v-3.5a1.5 1.5 0 0 1 1.5-1.5Z",
                    false,
                ),
                (
                    "M15 4h3.5a1.5 1.5 0 0 1 1.5 1.5v3.5a1.5 1.5 0 0 1-1.5 1.5h-3.5a1.5 1.5 0 0 1-1.5-1.5v-3.5a1.5 1.5 0 0 1 1.5-1.5Z",
                    false,
                ),
                (
                    "M5.5 13.5h3.5a1.5 1.5 0 0 1 1.5 1.5v3.5a1.5 1.5 0 0 1-1.5 1.5h-3.5a1.5 1.5 0 0 1-1.5-1.5v-3.5a1.5 1.5 0 0 1 1.5-1.5Z",
                    false,
                ),
                (
                    "M15 13.5h3.5a1.5 1.5 0 0 1 1.5 1.5v3.5a1.5 1.5 0 0 1-1.5 1.5h-3.5a1.5 1.5 0 0 1-1.5-1.5v-3.5a1.5 1.5 0 0 1 1.5-1.5Z",
                    false,
                ),
            ],
        ),
        (
            "sensor",
            &[
                ("M7.5 7.5h9v9h-9Z", false),
                (
                    "M10 3.6v3.9M14 3.6v3.9M10 16.5v3.9M14 16.5v3.9M3.6 10h3.9M3.6 14h3.9M16.5 10h3.9M16.5 14h3.9",
                    false,
                ),
            ],
        ),
        (
            "events",
            &[
                ("M7 16.4V11a5 5 0 0 1 10 0v5.4", false),
                ("M4.9 16.4h14.2", false),
                ("M10.1 19a2 2 0 0 0 3.8 0", false),
                ("M12 6V4.3", false),
            ],
        ),
        (
            "processor",
            &[
                (
                    "M8.5 7h7a1.5 1.5 0 0 1 1.5 1.5v7a1.5 1.5 0 0 1-1.5 1.5h-7a1.5 1.5 0 0 1-1.5-1.5v-7a1.5 1.5 0 0 1 1.5-1.5Z",
                    false,
                ),
                (
                    "M10 3.5V7M14 3.5V7M10 17v3.5M14 17v3.5M3.5 10H7M3.5 14H7M17 10h3.5M17 14h3.5",
                    false,
                ),
                ("M10.5 10.5h3v3h-3Z", true),
            ],
        ),
        (
            "graphics",
            &[
                (
                    "M4.5 6h15a1.5 1.5 0 0 1 1.5 1.5v8a1.5 1.5 0 0 1-1.5 1.5h-15A1.5 1.5 0 0 1 3 15.5v-8A1.5 1.5 0 0 1 4.5 6Z",
                    false,
                ),
                ("M7 17v3M10.5 17v3M14 17v3", false),
                ("M6.5 9h5v5h-5Z", true),
                ("M14.5 9.5h3M14.5 12.5h3", false),
            ],
        ),
        (
            "memory",
            &[
                (
                    "M4 6.5h16a1 1 0 0 1 1 1v7a1 1 0 0 1-1 1H4a1 1 0 0 1-1-1v-7a1 1 0 0 1 1-1Z",
                    false,
                ),
                ("M5.5 9h5v4h-5ZM13.5 9h5v4h-5Z", true),
                ("M6 15.5v2.4M9.5 15.5v2.4M14.5 15.5v2.4M18 15.5v2.4", false),
            ],
        ),
        (
            "drives",
            &[
                (
                    "M4.5 4.5h15a1.5 1.5 0 0 1 1.5 1.5v3.5a1.5 1.5 0 0 1-1.5 1.5h-15A1.5 1.5 0 0 1 3 9.5V6a1.5 1.5 0 0 1 1.5-1.5Z",
                    false,
                ),
                (
                    "M4.5 13h15a1.5 1.5 0 0 1 1.5 1.5V18a1.5 1.5 0 0 1-1.5 1.5h-15A1.5 1.5 0 0 1 3 18v-3.5A1.5 1.5 0 0 1 4.5 13Z",
                    false,
                ),
                ("M6.3 6.65a1.1 1.1 0 1 0 0 2.2 1.1 1.1 0 1 0 0-2.2Z", true),
                ("M6.3 15.15a1.1 1.1 0 1 0 0 2.2 1.1 1.1 0 1 0 0-2.2Z", true),
            ],
        ),
        (
            "network",
            &[
                ("M12 7.6v4.8", false),
                (
                    "M5.8 16.2v-2a1.8 1.8 0 0 1 1.8-1.8h8.8a1.8 1.8 0 0 1 1.8 1.8v2",
                    false,
                ),
                ("M12 3a2.3 2.3 0 1 0 0 4.6 2.3 2.3 0 1 0 0-4.6Z", true),
                ("M5.8 16.2a2.3 2.3 0 1 0 0 4.6 2.3 2.3 0 1 0 0-4.6Z", true),
                ("M18.2 16.2a2.3 2.3 0 1 0 0 4.6 2.3 2.3 0 1 0 0-4.6Z", true),
            ],
        ),
        (
            "wireless",
            &[
                ("M2.7 8.1a13.1 13.1 0 0 1 18.6 0", false),
                ("M5.9 11.6a8.6 8.6 0 0 1 12.2 0", false),
                ("M9 15.1a4.2 4.2 0 0 1 6 0", false),
                ("M12 17.4a1.3 1.3 0 1 0 0 2.6 1.3 1.3 0 1 0 0-2.6Z", true),
            ],
        ),
        (
            "battery",
            &[
                (
                    "M5 7.5h12.5a1.5 1.5 0 0 1 1.5 1.5v6a1.5 1.5 0 0 1-1.5 1.5H5A1.5 1.5 0 0 1 3.5 15V9A1.5 1.5 0 0 1 5 7.5Z",
                    false,
                ),
                ("M21.5 10.5v3", false),
                ("M6 10h6.5v4H6Z", true),
            ],
        ),
        ("curves", &[("M3.5 18.5h3c4 0 5-12 9-12h5", false)]),
        (
            "control",
            &[
                ("M3.5 8.5h17", false),
                ("M3.5 15.5h17", false),
                ("M9 6.3a2.2 2.2 0 1 0 0 4.4 2.2 2.2 0 1 0 0-4.4Z", true),
                ("M15 13.3a2.2 2.2 0 1 0 0 4.4 2.2 2.2 0 1 0 0-4.4Z", true),
            ],
        ),
        (
            "service",
            &[("M3.5 12.5h3.6l2.3-6.5 4.4 12 2.3-5.5h4.4", false)],
        ),
        ("command", &[("M9.5 6.5 15 12l-5.5 5.5", false)]),
        (
            "settings",
            &[
                ("M12 8.8a3.2 3.2 0 1 0 0 6.4 3.2 3.2 0 1 0 0-6.4Z", false),
                (
                    "M12 3.5V6M12 18v2.5M3.5 12H6M18 12h2.5M6 6l1.8 1.8M16.2 16.2 18 18M18 6l-1.8 1.8M7.8 16.2 6 18",
                    false,
                ),
            ],
        ),
        (
            "info",
            &[
                ("M12 3.5a8.5 8.5 0 1 0 0 17 8.5 8.5 0 1 0 0-17Z", false),
                ("M12 11.2v5.3", false),
                ("M12 6.8a1 1 0 1 0 0 2 1 1 0 1 0 0-2Z", true),
            ],
        ),
        (
            "search",
            &[
                ("M10.5 4a6.5 6.5 0 1 0 0 13 6.5 6.5 0 1 0 0-13Z", false),
                ("M15.3 15.3 20 20", false),
            ],
        ),
        (
            "connected",
            &[
                ("M9 15.5H7a3.5 3.5 0 1 1 0-7h2", false),
                ("M15 8.5h2a3.5 3.5 0 1 1 0 7h-2", false),
                ("M8.5 12h7", false),
            ],
        ),
        (
            "disconnected",
            &[
                ("M9 15.5H7a3.5 3.5 0 1 1 0-7h2", false),
                ("M15 8.5h2a3.5 3.5 0 1 1 0 7h-2", false),
                ("M8.5 12h1.6", false),
                ("M13.9 12h1.6", false),
            ],
        ),
        (
            "warning",
            &[
                ("M12 4.3 2.9 20.2h18.2L12 4.3Z", false),
                ("M12 10.2v4.1", false),
                ("M12 16.6a1 1 0 1 0 0 2 1 1 0 1 0 0-2Z", true),
            ],
        ),
        (
            "emergency",
            &[
                (
                    "M8.7 3.5h6.6l5.2 5.2v6.6l-5.2 5.2H8.7l-5.2-5.2V8.7l5.2-5.2Z",
                    false,
                ),
                ("M12 8v5.2", false),
                ("M12 15.9a1 1 0 1 0 0 2 1 1 0 1 0 0-2Z", true),
            ],
        ),
        ("check", &[("M5.5 12.6 9.8 16.8 18.5 7.4", false)]),
        (
            "waiting",
            &[("M12 3.5a8.5 8.5 0 1 0 0 17 8.5 8.5 0 1 0 0-17Z", false)],
        ),
        (
            "strip",
            &[
                (
                    "M4.5 4.5h15a1.5 1.5 0 0 1 1.5 1.5v12a1.5 1.5 0 0 1-1.5 1.5h-15A1.5 1.5 0 0 1 3 18V6a1.5 1.5 0 0 1 1.5-1.5Z",
                    false,
                ),
                ("M3 14.5h18", false),
            ],
        ),
        (
            "sun",
            &[
                ("M12 8.2a3.8 3.8 0 1 0 0 7.6 3.8 3.8 0 1 0 0-7.6Z", true),
                (
                    "M12 3v2.6M12 18.4v2.6M3 12h2.6M18.4 12h2.6M5.6 5.6 7.5 7.5M16.5 16.5 18.4 18.4M18.4 5.6 16.5 7.5M7.5 16.5 5.6 18.4",
                    false,
                ),
            ],
        ),
        (
            "moon",
            &[(
                "M12 3.2a6.4 6.4 0 0 0 8.8 8.8 8.8 8.8 0 1 1-8.8-8.8Z",
                false,
            )],
        ),
        (
            "display",
            &[
                (
                    "M4.5 4h15a1.5 1.5 0 0 1 1.5 1.5v8a1.5 1.5 0 0 1-1.5 1.5h-15A1.5 1.5 0 0 1 3 13.5v-8A1.5 1.5 0 0 1 4.5 4Z",
                    false,
                ),
                ("M12 15v3.4M8.3 18.4h7.4", false),
            ],
        ),
        ("minimise", &[("M4.5 12h15", false)]),
        (
            "maximise",
            &[(
                "M6.5 5h11a1.5 1.5 0 0 1 1.5 1.5v11a1.5 1.5 0 0 1-1.5 1.5h-11A1.5 1.5 0 0 1 5 17.5v-11A1.5 1.5 0 0 1 6.5 5Z",
                false,
            )],
        ),
        (
            "restore",
            &[
                (
                    "M6 8.5h8.5a1.5 1.5 0 0 1 1.5 1.5v8.5a1.5 1.5 0 0 1-1.5 1.5H6A1.5 1.5 0 0 1 4.5 18.5V10A1.5 1.5 0 0 1 6 8.5Z",
                    false,
                ),
                ("M8.5 5h8a3 3 0 0 1 3 3v8", false),
            ],
        ),
        ("close", &[("M5 5l14 14M19 5 5 19", false)]),
        (
            "fold",
            &[
                ("M11.5 6.5 6 12l5.5 5.5", false),
                ("M18 6.5 12.5 12l5.5 5.5", false),
            ],
        ),
        (
            "unfold",
            &[
                ("M12.5 6.5 18 12l-5.5 5.5", false),
                ("M6 6.5 11.5 12 6 17.5", false),
            ],
        ),
        (
            "shield",
            &[
                (
                    "M12 2.4 20.1 5.25v6.15c0 4.8-3.3 8.4-8.1 10.2-4.8-1.8-8.1-5.4-8.1-10.2V5.25L12 2.4Z",
                    false,
                ),
                ("M8.85 12.15 11.1 14.55l4.2-4.8", false),
            ],
        ),
        (
            "temperature",
            &[
                ("M14 13.8V5.5a2 2 0 0 0-4 0v8.3a3.6 3.6 0 1 0 4 0Z", false),
                ("M12 15a1.8 1.8 0 1 0 0 3.6 1.8 1.8 0 1 0 0-3.6Z", true),
            ],
        ),
        (
            "speed",
            &[
                ("M4.5 17.5a7.5 7.5 0 1 1 15 0", false),
                ("M12 17.5 16.2 12", false),
                ("M12 16.1a1.4 1.4 0 1 0 0 2.8 1.4 1.4 0 1 0 0-2.8Z", true),
            ],
        ),
        (
            "voltage",
            &[("M13.6 3 6.6 13.5H11L10.4 21l7-10.5H13z", false)],
        ),
        (
            "load",
            &[
                ("M4 9.5h16a2.5 2.5 0 0 1 0 5H4a2.5 2.5 0 0 1 0-5Z", false),
                ("M4 9.5h5.5v5H4a2.5 2.5 0 0 1 0-5Z", true),
            ],
        ),
        (
            "clock",
            &[
                ("M12 3.5a8.5 8.5 0 1 0 0 17 8.5 8.5 0 1 0 0-17Z", false),
                ("M12 7.2v5.1l3.4 2", false),
            ],
        ),
        (
            "power",
            &[("M7.9 6.7a7 7 0 1 0 8.2 0", false), ("M12 3.4v7.8", false)],
        ),
        (
            "throughput",
            &[
                ("M8 20V4.8", false),
                ("M4.6 8.2 8 4.8l3.4 3.4", false),
                ("M16 4v15.2", false),
                ("M12.6 15.8 16 19.2l3.4-3.4", false),
            ],
        ),
        (
            "data",
            &[
                (
                    "M4.5 6.5c0-1.7 3.4-3 7.5-3s7.5 1.3 7.5 3-3.4 3-7.5 3-7.5-1.3-7.5-3Z",
                    false,
                ),
                ("M4.5 6.5v11c0 1.7 3.4 3 7.5 3s7.5-1.3 7.5-3v-11", false),
                ("M4.5 12c0 1.7 3.4 3 7.5 3s7.5-1.3 7.5-3", false),
            ],
        ),
        (
            "done",
            &[
                ("M12 3.5a8.5 8.5 0 1 0 0 17 8.5 8.5 0 1 0 0-17Z", false),
                ("M8.1 12.3 10.8 15 16 9.3", false),
            ],
        ),
        (
            "failed",
            &[
                ("M12 3.5a8.5 8.5 0 1 0 0 17 8.5 8.5 0 1 0 0-17Z", false),
                ("M8.9 8.9l6.2 6.2M15.1 8.9l-6.2 6.2", false),
            ],
        ),
        (
            "absent",
            &[
                ("M12 3.5a8.5 8.5 0 1 0 0 17 8.5 8.5 0 1 0 0-17Z", false),
                ("M8.4 12h7.2", false),
            ],
        ),
        ("plus", &[("M6 12h12", false), ("M12 6v12", false)]),
        ("minus", &[("M6 12h12", false)]),
        (
            "star",
            &[(
                "M12 3.6l2.6 5.3 5.8.8-4.2 4.1 1 5.8L12 16.9l-5.2 2.7 1-5.8-4.2-4.1 5.8-.8L12 3.6Z",
                false,
            )],
        ),
        (
            "starred",
            &[(
                "M12 3.6l2.6 5.3 5.8.8-4.2 4.1 1 5.8L12 16.9l-5.2 2.7 1-5.8-4.2-4.1 5.8-.8L12 3.6Z",
                true,
            )],
        ),
        (
            "shown",
            &[
                (
                    "M2.8 12c2.2-4 5.4-6 9.2-6s7 2 9.2 6c-2.2 4-5.4 6-9.2 6s-7-2-9.2-6Z",
                    false,
                ),
                ("M12 9.6a2.4 2.4 0 1 0 0 4.8 2.4 2.4 0 1 0 0-4.8Z", true),
            ],
        ),
        (
            "hidden",
            &[
                (
                    "M2.8 12c2.2-4 5.4-6 9.2-6s7 2 9.2 6c-2.2 4-5.4 6-9.2 6s-7-2-9.2-6Z",
                    false,
                ),
                ("M12 9.6a2.4 2.4 0 1 0 0 4.8 2.4 2.4 0 1 0 0-4.8Z", true),
                ("M5 4.5 19 19.5", false),
            ],
        ),
        ("branch", &[("M9.5 6.5 15 12l-5.5 5.5", false)]),
        (
            "trash",
            &[
                ("M4.5 6.5h15", false),
                ("M9.5 6.5V4.5h5v2", false),
                (
                    "M6.5 6.5l.9 12.6a1.5 1.5 0 0 0 1.5 1.4h6.2a1.5 1.5 0 0 0 1.5-1.4l.9-12.6",
                    false,
                ),
                ("M10 10.5v6M14 10.5v6", false),
            ],
        ),
        (
            "more",
            &[
                ("M6 10.6a1.4 1.4 0 1 0 0 2.8 1.4 1.4 0 1 0 0-2.8Z", true),
                ("M12 10.6a1.4 1.4 0 1 0 0 2.8 1.4 1.4 0 1 0 0-2.8Z", true),
                ("M18 10.6a1.4 1.4 0 1 0 0 2.8 1.4 1.4 0 1 0 0-2.8Z", true),
            ],
        ),
        (
            "measuring",
            &[
                ("M12 3.5a8.5 8.5 0 1 0 0 17 8.5 8.5 0 1 0 0-17Z", false),
                ("M12 9.1a2.9 2.9 0 1 0 0 5.8 2.9 2.9 0 1 0 0-5.8Z", true),
            ],
        ),
        (
            "signal",
            &[("M5 19v-3.5M9.7 19v-7M14.3 19v-10.5M19 19V5", false)],
        ),
        (
            "level",
            &[
                (
                    "M8 4h8a2.5 2.5 0 0 1 2.5 2.5v11a2.5 2.5 0 0 1-2.5 2.5H8a2.5 2.5 0 0 1-2.5-2.5v-11A2.5 2.5 0 0 1 8 4Z",
                    false,
                ),
                ("M8 11h8v6.5H8Z", true),
            ],
        ),
        (
            "energy",
            &[
                ("M12 3a9 9 0 1 0 0 18 9 9 0 1 0 0-18Z", false),
                ("M13.3 5.5 8.2 12.9h3.4l-.9 5.6 5.1-7.4h-3.4l.9-5.6Z", true),
            ],
        ),
        (
            "duration",
            &[
                ("M6.5 4h11M6.5 20h11", false),
                ("M8 4v2.8l4 5.2 4-5.2V4M8 20v-2.8l4-5.2 4 5.2V20", false),
                ("M10 19.1h4L12 16.3Z", true),
            ],
        ),
        (
            "count",
            &[(
                "M10 4.5 8.5 19.5M15.5 4.5 14 19.5M5 9.2h14.5M4.5 14.8h14.5",
                false,
            )],
        ),
        (
            "plug",
            &[
                ("M9.5 3v4.5M14.5 3v4.5", false),
                ("M6.5 7.5h11v3a5.5 5.5 0 0 1-11 0Z", false),
                ("M12 16v5", false),
            ],
        ),
        (
            "drop",
            &[(
                "M12 3.5c-3.2 4-6.5 7.4-6.5 11a6.5 6.5 0 0 0 13 0c0-3.6-3.3-7-6.5-11Z",
                false,
            )],
        ),
        (
            "board",
            &[
                (
                    "M4.5 3.5h15a1.5 1.5 0 0 1 1.5 1.5v14a1.5 1.5 0 0 1-1.5 1.5h-15A1.5 1.5 0 0 1 3 19V5a1.5 1.5 0 0 1 1.5-1.5Z",
                    false,
                ),
                ("M6.5 7h5v5h-5Z", false),
                ("M14.5 7v5M18 7v5", false),
                ("M6.5 16h11.5", false),
            ],
        ),
    ];

    /// Each glyph's paths stand in the table as they stand in the glyph.
    #[test]
    fn each_glyph_s_paths_are_as_written() {
        assert_eq!(PATHS.len(), ALL.len());
        for icon in ALL {
            let (_, theirs) = PATHS
                .iter()
                .find(|(name, _)| *name == icon.name())
                .unwrap_or_else(|| panic!("{} is in the table", icon.name()));
            let ours: Vec<(&str, bool)> = icon
                .parts()
                .iter()
                .map(|part| (part.d, part.solid))
                .collect();
            assert_eq!(ours, *theirs, "{}", icon.name());
        }
    }

    /// Every glyph drawn by the loader the window draws it with, a pixel to
    /// a unit of its box and with four units of room around the box: drawn
    /// at all, nothing of it outside the box - its strokes, round ends and
    /// joins included -, and no picture another's but the tree's chevron,
    /// which is the palette's command (`Branch` and `Command`, one path).
    #[test]
    #[expect(
        clippy::default_trait_access,
        reason = "the loader's options are resvg's, a crate the window does not name"
    )]
    fn every_glyph_is_drawn_inside_its_box_and_none_is_another_s() {
        const ROOM: usize = 4;
        const SIDE: usize = 24 + 2 * ROOM;
        let drawn: Vec<(Icon, Vec<u8>)> = ALL
            .into_iter()
            .map(|icon| {
                let roomy = icon
                    .svg()
                    .replace(
                        r#"width="24" height="24" viewBox="0 0 24 24""#,
                        r#"width="32" height="32" viewBox="-4 -4 32 32""#,
                    )
                    .into_bytes();
                let picture = egui_extras::image::load_svg_bytes_with_size(
                    &roomy,
                    egui::SizeHint::Size {
                        width: 32,
                        height: 32,
                        maintain_aspect_ratio: true,
                    },
                    &Default::default(),
                )
                .unwrap_or_else(|error| panic!("{}: {error}", icon.name()));
                assert_eq!(picture.resolution(), [SIDE, SIDE], "{}", icon.name());
                (icon, picture.pixels().iter().map(Color32::a).collect())
            })
            .collect();
        let inside = |at: usize| {
            let (x, y) = (at % SIDE, at / SIDE);
            (ROOM..ROOM + 24).contains(&x) && (ROOM..ROOM + 24).contains(&y)
        };
        for (icon, cover) in &drawn {
            assert!(
                cover.iter().any(|a| *a > 0),
                "{} draws nothing",
                icon.name()
            );
            let outside: Vec<(usize, usize)> = (0..cover.len())
                .filter(|at| !inside(*at) && cover.get(*at).is_some_and(|a| *a > 0))
                .map(|at| (at % SIDE, at / SIDE))
                .collect();
            assert!(
                outside.is_empty(),
                "{} reaches past its box at {outside:?}",
                icon.name()
            );
        }
        for (at, (icon, cover)) in drawn.iter().enumerate() {
            for (other, theirs) in drawn.iter().skip(at + 1) {
                let pair = [*icon, *other];
                if pair == [Icon::Command, Icon::Branch] {
                    assert_eq!(cover, theirs);
                    continue;
                }
                assert_ne!(cover, theirs, "{} and {}", icon.name(), other.name());
            }
        }
    }

    /// The plug of the current, the drop of the flow and the chip on the
    /// board (decided on 2026-11-21) are drawn as the set draws: outlines
    /// alone, in the set's box and stroke.
    #[test]
    fn the_plug_the_drop_and_the_board_are_outlines_in_the_set_s_box_and_stroke() {
        for icon in [Icon::Plug, Icon::Drop, Icon::Board] {
            assert!(
                icon.parts().iter().all(|part| !part.solid),
                "{} has a filled part",
                icon.name()
            );
            let svg = icon.svg();
            assert!(svg.contains(r#"viewBox="0 0 24 24""#), "{svg}");
            assert!(svg.contains(r#"stroke-width="1.8""#), "{svg}");
            assert!(ALL.contains(&icon), "{}", icon.name());
        }
        assert_ne!(Icon::Board.parts().len(), 0);
        assert_ne!(Icon::Board.name(), Icon::Processor.name());
    }
}
