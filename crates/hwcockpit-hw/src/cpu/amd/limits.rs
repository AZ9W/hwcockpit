// SPDX-License-Identifier: MPL-2.0
//
// This file contains logic ported from LibreHardwareMonitor and therefore stays
// under the Mozilla Public License 2.0 (ADR-0003).
// Copyright (C) LibreHardwareMonitor and Contributors.
//
// Source:  LibreHardwareMonitor 0.9.6 (Directory.Build.props, <Version>)
//          LibreHardwareMonitorLib/Hardware/Cpu/Amd17Cpu.cs
//            - lines 279-289: which parts report Tctl above the die, and by
//              how much, matched by the processor's name
//            - lines 295-307: the die is Tctl less that offset; without one
//              the two are the same
//
//! What AMD states as the limit of a part, by brand string (ADR-0172).
//!
//! No register reports the limit on Zen (`amd.rs`). AMD states one per part, as
//! "Max. Operating Temperature (Tjmax)" on the part's page at amd.com, and the
//! figures differ - 89 °C on a Ryzen 7 7800X3D, 105 °C on a Ryzen 7 5700U.
//! [`PARTS`] holds the figures, each read on the page named beside it, on
//! 2026-10-19 or, where the table says so, on 2026-11-28; a part missing from
//! it gets no figure, and the service stays with what it assumes (ADR-0020).
//!
//! # The figure in Tctl
//!
//! The emergency rule watches Tctl. On most parts Tctl is the die's
//! temperature; on a few early ones it stands a fixed offset above it
//! ([`tctl_offset`]). AMD's figure is the die's, so on those the offset is
//! added: the limit in the reading the rule watches ([`stated_limit`]).
//! On the Ryzen 7 2700X and the Threadripper 1900 and 2900 series that
//! makes 95 °C Tctl - AMD's 85 and 68 °C plus 10 and 27 K -, on the Ryzen 5
//! 1600X, Ryzen 7 1700X and Ryzen 7 1800X 115 °C Tctl.
//!
//! # How a part is matched
//!
//! By whole words, never by a piece of one. The brand string is cut at
//! white space, and a part matches where its name's words stand in it one
//! after the other, each equal to one of the brand string's words (ASCII
//! case ignored). So "Ryzen 7 1700" does not match "AMD Ryzen 7 1700X
//! Eight-Core Processor", "Ryzen 7 7800X" does not match a 7800X3D, and
//! "Ryzen 7 7700" does not match "Ryzen 7 PRO 7745": a part AMD names
//! differently is a part of its own, with a page of its own, and a part the
//! table does not name is no worse off than before it existed.
//!
//! # Where this parts company with LibreHardwareMonitor
//!
//! **Whole words for the offset as well.** LHM asks whether the name
//! contains "1700X" anywhere, or "Threadripper 19"; this asks for a word
//! that is "1700X", or a word after "Threadripper" that begins with "19".
//! On every brand string AMD gives the two agree; a word that merely ends
//! in "1700X" is matched by LHM and not here.
//!
//! **The offset is not taken off.** The template offers the die beside
//! Tctl where a part has an offset (`Amd17Cpu.cs`); HardwareCockpit reports Tctl alone (`amd.rs`), and uses
//! the offset only to put AMD's figure into Tctl.

/// One part AMD states a limit for.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Part {
    /// Its name in the brand string, word by word: "Ryzen 7 7800X3D".
    name: &'static str,
    /// AMD's "Max. Operating Temperature (Tjmax)", in degrees Celsius: the
    /// die's temperature, not Tctl where the two differ.
    tj_max: f32,
}

/// The parts AMD states a limit for, with the page each figure was read on
/// (2026-10-19; the desktop parts of the Ryzen 3000, 5000, 7000, 8000 and
/// 9000 series added on 2026-11-28, on that day). Kept by hand: a new part
/// is a line, and its figure is read on AMD's page before it is written in
/// (ADR-0172).
const PARTS: &[Part] = &[
    // Desktop.
    // https://www.amd.com/en/products/processors/desktops/ryzen/7000-series/amd-ryzen-7-7800x3d.html
    Part {
        name: "Ryzen 7 7800X3D",
        tj_max: 89.0,
    },
    // https://www.amd.com/en/products/processors/desktops/ryzen/5000-series/amd-ryzen-9-5900x.html
    Part {
        name: "Ryzen 9 5900X",
        tj_max: 90.0,
    },
    // https://www.amd.com/en/products/processors/desktops/ryzen/7000-series/amd-ryzen-7-7700.html
    Part {
        name: "Ryzen 7 7700",
        tj_max: 95.0,
    },
    // https://www.amd.com/en/products/processors/desktops/ryzen/9000-series/amd-ryzen-9-9950x3d.html
    Part {
        name: "Ryzen 9 9950X3D",
        tj_max: 95.0,
    },
    // https://www.amd.com/en/products/processors/desktops/ryzen/9000-series/amd-ryzen-7-9850x3d.html
    Part {
        name: "Ryzen 7 9850X3D",
        tj_max: 95.0,
    },
    // Desktop, read on 2026-11-28.
    // https://www.amd.com/en/support/downloads/drivers.html/processors/ryzen/ryzen-3000-series/amd-ryzen-5-3600.html
    Part {
        name: "Ryzen 5 3600",
        tj_max: 95.0,
    },
    // https://www.amd.com/en/support/downloads/drivers.html/processors/ryzen/ryzen-3000-series/amd-ryzen-5-3600x.html
    Part {
        name: "Ryzen 5 3600X",
        tj_max: 95.0,
    },
    // https://www.amd.com/en/support/downloads/drivers.html/processors/ryzen/ryzen-3000-series/amd-ryzen-7-3700x.html
    Part {
        name: "Ryzen 7 3700X",
        tj_max: 95.0,
    },
    // https://www.amd.com/en/support/downloads/drivers.html/processors/ryzen/ryzen-3000-series/amd-ryzen-9-3900x.html
    Part {
        name: "Ryzen 9 3900X",
        tj_max: 95.0,
    },
    // https://www.amd.com/en/support/downloads/drivers.html/processors/ryzen/ryzen-5000-series/amd-ryzen-5-5500.html
    Part {
        name: "Ryzen 5 5500",
        tj_max: 90.0,
    },
    // https://www.amd.com/en/support/downloads/drivers.html/processors/ryzen/ryzen-5000-series/amd-ryzen-5-5600.html
    Part {
        name: "Ryzen 5 5600",
        tj_max: 90.0,
    },
    // https://www.amd.com/en/products/processors/desktops/ryzen/5000-series/amd-ryzen-5-5600x.html
    Part {
        name: "Ryzen 5 5600X",
        tj_max: 95.0,
    },
    // https://www.amd.com/en/support/downloads/drivers.html/processors/ryzen/ryzen-5000-series/amd-ryzen-5-5600g.html
    Part {
        name: "Ryzen 5 5600G",
        tj_max: 95.0,
    },
    // https://www.amd.com/en/support/downloads/drivers.html/processors/ryzen/ryzen-5000-series/amd-ryzen-7-5700g.html
    Part {
        name: "Ryzen 7 5700G",
        tj_max: 95.0,
    },
    // https://www.amd.com/en/support/downloads/drivers.html/processors/ryzen/ryzen-5000-series/amd-ryzen-7-5700x.html
    Part {
        name: "Ryzen 7 5700X",
        tj_max: 90.0,
    },
    // https://www.amd.com/en/support/downloads/drivers.html/processors/ryzen/ryzen-5000-series/amd-ryzen-7-5700x3d.html
    Part {
        name: "Ryzen 7 5700X3D",
        tj_max: 90.0,
    },
    // https://www.amd.com/en/products/processors/desktops/ryzen/5000-series/amd-ryzen-7-5800x.html
    Part {
        name: "Ryzen 7 5800X",
        tj_max: 90.0,
    },
    // https://www.amd.com/en/products/processors/desktops/ryzen/5000-series/amd-ryzen-7-5800x3d.html
    Part {
        name: "Ryzen 7 5800X3D",
        tj_max: 90.0,
    },
    // https://www.amd.com/en/products/processors/desktops/ryzen/5000-series/amd-ryzen-9-5950x.html
    Part {
        name: "Ryzen 9 5950X",
        tj_max: 90.0,
    },
    // https://www.amd.com/en/products/processors/desktops/ryzen/7000-series/amd-ryzen-5-7500f.html
    Part {
        name: "Ryzen 5 7500F",
        tj_max: 95.0,
    },
    // https://www.amd.com/en/products/processors/desktops/ryzen/7000-series/amd-ryzen-5-7600.html
    Part {
        name: "Ryzen 5 7600",
        tj_max: 95.0,
    },
    // https://www.amd.com/en/products/processors/desktops/ryzen/7000-series/amd-ryzen-5-7600x.html
    Part {
        name: "Ryzen 5 7600X",
        tj_max: 95.0,
    },
    // https://www.amd.com/en/products/processors/desktops/ryzen/7000-series/amd-ryzen-7-7700x.html
    Part {
        name: "Ryzen 7 7700X",
        tj_max: 95.0,
    },
    // https://www.amd.com/en/products/processors/desktops/ryzen/7000-series/amd-ryzen-9-7900.html
    Part {
        name: "Ryzen 9 7900",
        tj_max: 95.0,
    },
    // https://www.amd.com/en/products/processors/desktops/ryzen/7000-series/amd-ryzen-9-7900x.html
    Part {
        name: "Ryzen 9 7900X",
        tj_max: 95.0,
    },
    // https://www.amd.com/en/products/processors/desktops/ryzen/7000-series/amd-ryzen-9-7900x3d.html
    Part {
        name: "Ryzen 9 7900X3D",
        tj_max: 89.0,
    },
    // https://www.amd.com/en/products/processors/desktops/ryzen/7000-series/amd-ryzen-9-7950x.html
    Part {
        name: "Ryzen 9 7950X",
        tj_max: 95.0,
    },
    // https://www.amd.com/en/products/processors/desktops/ryzen/7000-series/amd-ryzen-9-7950x3d.html
    Part {
        name: "Ryzen 9 7950X3D",
        tj_max: 89.0,
    },
    // https://www.amd.com/en/products/processors/desktops/ryzen/8000-series/amd-ryzen-5-8600g.html
    Part {
        name: "Ryzen 5 8600G",
        tj_max: 95.0,
    },
    // https://www.amd.com/en/products/processors/desktops/ryzen/8000-series/amd-ryzen-7-8700g.html
    Part {
        name: "Ryzen 7 8700G",
        tj_max: 95.0,
    },
    // https://www.amd.com/en/products/processors/desktops/ryzen/9000-series/amd-ryzen-5-9600x.html
    Part {
        name: "Ryzen 5 9600X",
        tj_max: 95.0,
    },
    // https://www.amd.com/en/products/processors/desktops/ryzen/9000-series/amd-ryzen-7-9700x.html
    Part {
        name: "Ryzen 7 9700X",
        tj_max: 95.0,
    },
    // https://www.amd.com/en/products/processors/desktops/ryzen/9000-series/amd-ryzen-7-9800x3d.html
    Part {
        name: "Ryzen 7 9800X3D",
        tj_max: 95.0,
    },
    // https://www.amd.com/en/products/processors/desktops/ryzen/9000-series/amd-ryzen-9-9900x.html
    Part {
        name: "Ryzen 9 9900X",
        tj_max: 95.0,
    },
    // https://www.amd.com/en/products/processors/desktops/ryzen/9000-series/amd-ryzen-9-9900x3d.html
    Part {
        name: "Ryzen 9 9900X3D",
        tj_max: 95.0,
    },
    // https://www.amd.com/en/products/processors/desktops/ryzen/9000-series/amd-ryzen-9-9950x.html
    Part {
        name: "Ryzen 9 9950X",
        tj_max: 95.0,
    },
    // Notebook.
    // https://www.amd.com/en/products/processors/laptop/ryzen/100-series/amd-ryzen-7-170.html
    Part {
        name: "Ryzen 7 170",
        tj_max: 95.0,
    },
    // https://www.amd.com/en/products/processors/laptop/ryzen/8000-series/amd-ryzen-7-8745hs.html
    Part {
        name: "Ryzen 7 8745HS",
        tj_max: 100.0,
    },
    // https://www.amd.com/en/products/processors/laptop/ryzen/7000-series/amd-ryzen-5-7640hs.html
    Part {
        name: "Ryzen 5 7640HS",
        tj_max: 100.0,
    },
    // https://www.amd.com/en/products/processors/laptop/ryzen/8000-series/amd-ryzen-9-8945hx.html
    Part {
        name: "Ryzen 9 8945HX",
        tj_max: 100.0,
    },
    // https://www.amd.com/en/products/processors/laptop/ryzen/9000-series/amd-ryzen-9-9955hx.html
    Part {
        name: "Ryzen 9 9955HX",
        tj_max: 100.0,
    },
    // https://www.amd.com/en/products/processors/laptop/ryzen/ai-300-series/amd-ryzen-ai-7-350.html
    Part {
        name: "Ryzen AI 7 350",
        tj_max: 100.0,
    },
    // https://www.amd.com/en/support/downloads/drivers.html/processors/ryzen/ryzen-5000-series/amd-ryzen-5-5500u.html
    Part {
        name: "Ryzen 5 5500U",
        tj_max: 105.0,
    },
    // https://www.amd.com/en/support/downloads/drivers.html/processors/ryzen/ryzen-5000-series/amd-ryzen-7-5700u.html
    Part {
        name: "Ryzen 7 5700U",
        tj_max: 105.0,
    },
    // Early parts whose Tctl stands above the die (`tctl_offset`).
    // https://www.amd.com/en/support/downloads/drivers.html/processors/ryzen/ryzen-1000-series/amd-ryzen-5-1600x.html
    Part {
        name: "Ryzen 5 1600X",
        tj_max: 95.0,
    },
    // https://www.amd.com/en/support/downloads/drivers.html/processors/ryzen/ryzen-1000-series/amd-ryzen-7-1700x.html
    Part {
        name: "Ryzen 7 1700X",
        tj_max: 95.0,
    },
    // https://www.amd.com/en/support/downloads/drivers.html/processors/ryzen/ryzen-1000-series/amd-ryzen-7-1800x.html
    Part {
        name: "Ryzen 7 1800X",
        tj_max: 95.0,
    },
    // https://www.amd.com/en/support/downloads/drivers.html/processors/ryzen/ryzen-2000-series/amd-ryzen-7-2700x.html
    Part {
        name: "Ryzen 7 2700X",
        tj_max: 85.0,
    },
    // https://www.amd.com/en/support/downloads/drivers.html/processors/ryzen-threadripper/ryzen-threadripper-1000-series/amd-ryzen-threadripper-1900x.html
    Part {
        name: "Ryzen Threadripper 1900X",
        tj_max: 68.0,
    },
    // https://www.amd.com/en/support/downloads/drivers.html/processors/ryzen-threadripper/ryzen-threadripper-1000-series/amd-ryzen-threadripper-1920x.html
    Part {
        name: "Ryzen Threadripper 1920X",
        tj_max: 68.0,
    },
    // https://www.amd.com/en/support/downloads/drivers.html/processors/ryzen-threadripper/ryzen-threadripper-1000-series/amd-ryzen-threadripper-1950x.html
    Part {
        name: "Ryzen Threadripper 1950X",
        tj_max: 68.0,
    },
    // https://www.amd.com/en/support/downloads/drivers.html/processors/ryzen-threadripper/ryzen-threadripper-2000-series/amd-ryzen-threadripper-2920x.html
    Part {
        name: "Ryzen Threadripper 2920X",
        tj_max: 68.0,
    },
    // https://www.amd.com/en/support/downloads/drivers.html/processors/ryzen-threadripper/ryzen-threadripper-2000-series/amd-ryzen-threadripper-2950x.html
    Part {
        name: "Ryzen Threadripper 2950X",
        tj_max: 68.0,
    },
    // https://www.amd.com/en/support/downloads/drivers.html/processors/ryzen-threadripper/ryzen-threadripper-2000-series/amd-ryzen-threadripper-2970wx.html
    Part {
        name: "Ryzen Threadripper 2970WX",
        tj_max: 68.0,
    },
    // https://www.amd.com/en/support/downloads/drivers.html/processors/ryzen-threadripper/ryzen-threadripper-2000-series/amd-ryzen-threadripper-2990wx.html
    Part {
        name: "Ryzen Threadripper 2990WX",
        tj_max: 68.0,
    },
];

/// The limit AMD states for the part `brand` names, in Tctl: its figure
/// plus the part's Tctl offset. `None` for a part [`PARTS`] does not name.
///
/// A part with an offset and no figure gets nothing either - not 95 °C plus the
/// offset. What the service assumes without a figure is 95 °C Tctl (ADR-0020),
/// and on the parts whose figure is known the sum comes out at that 95 as often
/// as above it (2700X, Threadripper): adding the offset to an assumption would
/// be a guess about a part nobody has read a figure for.
#[must_use]
pub(in crate::cpu) fn stated_limit(brand: &str) -> Option<f32> {
    stated_tj_max(brand).map(|tj_max| tj_max + tctl_offset(brand))
}

/// AMD's "Max. Operating Temperature (Tjmax)" of the part `brand` names,
/// as it stands on AMD's page - the die's. `None` for a part [`PARTS`] does
/// not name.
#[must_use]
fn stated_tj_max(brand: &str) -> Option<f32> {
    part(brand).map(|part| part.tj_max)
}

/// The one line of [`PARTS`] that `brand` names, if any.
fn part(brand: &str) -> Option<&'static Part> {
    let words: Vec<&str> = brand.split_whitespace().collect();
    PARTS.iter().find(|part| names(&words, part.name))
}

/// Whether the words of `name` stand in `words` one after the other, each
/// equal to one of them.
fn names(words: &[&str], name: &str) -> bool {
    let wanted: Vec<&str> = name.split_whitespace().collect();
    // `windows` wants a length of at least one; a name of no words names
    // nothing.
    !wanted.is_empty()
        && words.windows(wanted.len()).any(|run| {
            run.iter()
                .zip(&wanted)
                .all(|(word, want)| word.eq_ignore_ascii_case(want))
        })
}

/// How far Tctl stands above the die on the part `brand` names, in kelvin:
/// 20 on the Ryzen 5 1600X, Ryzen 7 1700X and Ryzen 7 1800X, 27 on the
/// Threadripper 1900 and 2900 series, 10 on the Ryzen 7 2700X, nought
/// everywhere else (`Amd17Cpu.cs`, lines 282-289).
#[must_use]
fn tctl_offset(brand: &str) -> f32 {
    let words: Vec<&str> = brand.split_whitespace().collect();
    let has = |model: &str| words.iter().any(|word| word.eq_ignore_ascii_case(model));
    let threadripper = |series: &str| {
        words.windows(2).any(|pair| {
            matches!(pair, [first, second]
                if first.eq_ignore_ascii_case("Threadripper") && second.starts_with(series))
        })
    };
    if has("1600X") || has("1700X") || has("1800X") {
        20.0
    } else if threadripper("19") || threadripper("29") {
        27.0
    } else if has("2700X") {
        10.0
    } else {
        0.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Brand strings in the form AMD's processors give them through CPUID -
    /// "AMD", the part, and a tail that names the cores or the graphics -,
    /// the line each is to find, and that line's figure.
    const BRANDS: &[(&str, &str, f32)] = &[
        (
            "AMD Ryzen 7 7800X3D 8-Core Processor",
            "Ryzen 7 7800X3D",
            89.0,
        ),
        ("AMD Ryzen 9 5900X 12-Core Processor", "Ryzen 9 5900X", 90.0),
        ("AMD Ryzen 7 7700 8-Core Processor", "Ryzen 7 7700", 95.0),
        (
            "AMD Ryzen 9 9950X3D 16-Core Processor",
            "Ryzen 9 9950X3D",
            95.0,
        ),
        (
            "AMD Ryzen 7 9850X3D 8-Core Processor",
            "Ryzen 7 9850X3D",
            95.0,
        ),
        ("AMD Ryzen 5 3600 6-Core Processor", "Ryzen 5 3600", 95.0),
        ("AMD Ryzen 5 3600X 6-Core Processor", "Ryzen 5 3600X", 95.0),
        ("AMD Ryzen 7 3700X 8-Core Processor", "Ryzen 7 3700X", 95.0),
        ("AMD Ryzen 9 3900X 12-Core Processor", "Ryzen 9 3900X", 95.0),
        ("AMD Ryzen 5 5500 6-Core Processor", "Ryzen 5 5500", 90.0),
        ("AMD Ryzen 5 5600 6-Core Processor", "Ryzen 5 5600", 90.0),
        ("AMD Ryzen 5 5600X 6-Core Processor", "Ryzen 5 5600X", 95.0),
        (
            "AMD Ryzen 5 5600G with Radeon Graphics",
            "Ryzen 5 5600G",
            95.0,
        ),
        (
            "AMD Ryzen 7 5700G with Radeon Graphics",
            "Ryzen 7 5700G",
            95.0,
        ),
        ("AMD Ryzen 7 5700X 8-Core Processor", "Ryzen 7 5700X", 90.0),
        (
            "AMD Ryzen 7 5700X3D 8-Core Processor",
            "Ryzen 7 5700X3D",
            90.0,
        ),
        ("AMD Ryzen 7 5800X 8-Core Processor", "Ryzen 7 5800X", 90.0),
        (
            "AMD Ryzen 7 5800X3D 8-Core Processor",
            "Ryzen 7 5800X3D",
            90.0,
        ),
        ("AMD Ryzen 9 5950X 16-Core Processor", "Ryzen 9 5950X", 90.0),
        ("AMD Ryzen 5 7500F 6-Core Processor", "Ryzen 5 7500F", 95.0),
        ("AMD Ryzen 5 7600 6-Core Processor", "Ryzen 5 7600", 95.0),
        ("AMD Ryzen 5 7600X 6-Core Processor", "Ryzen 5 7600X", 95.0),
        ("AMD Ryzen 7 7700X 8-Core Processor", "Ryzen 7 7700X", 95.0),
        ("AMD Ryzen 9 7900 12-Core Processor", "Ryzen 9 7900", 95.0),
        ("AMD Ryzen 9 7900X 12-Core Processor", "Ryzen 9 7900X", 95.0),
        (
            "AMD Ryzen 9 7900X3D 12-Core Processor",
            "Ryzen 9 7900X3D",
            89.0,
        ),
        ("AMD Ryzen 9 7950X 16-Core Processor", "Ryzen 9 7950X", 95.0),
        (
            "AMD Ryzen 9 7950X3D 16-Core Processor",
            "Ryzen 9 7950X3D",
            89.0,
        ),
        (
            "AMD Ryzen 5 8600G w/ Radeon 760M Graphics",
            "Ryzen 5 8600G",
            95.0,
        ),
        (
            "AMD Ryzen 7 8700G w/ Radeon 780M Graphics",
            "Ryzen 7 8700G",
            95.0,
        ),
        ("AMD Ryzen 5 9600X 6-Core Processor", "Ryzen 5 9600X", 95.0),
        ("AMD Ryzen 7 9700X 8-Core Processor", "Ryzen 7 9700X", 95.0),
        (
            "AMD Ryzen 7 9800X3D 8-Core Processor",
            "Ryzen 7 9800X3D",
            95.0,
        ),
        ("AMD Ryzen 9 9900X 12-Core Processor", "Ryzen 9 9900X", 95.0),
        (
            "AMD Ryzen 9 9900X3D 12-Core Processor",
            "Ryzen 9 9900X3D",
            95.0,
        ),
        ("AMD Ryzen 9 9950X 16-Core Processor", "Ryzen 9 9950X", 95.0),
        (
            "AMD Ryzen 7 170 w/ Radeon 780M Graphics",
            "Ryzen 7 170",
            95.0,
        ),
        (
            "AMD Ryzen 7 8745HS w/ Radeon 780M Graphics",
            "Ryzen 7 8745HS",
            100.0,
        ),
        (
            "AMD Ryzen 5 7640HS w/ Radeon 760M Graphics",
            "Ryzen 5 7640HS",
            100.0,
        ),
        (
            "AMD Ryzen 9 8945HX with Radeon Graphics",
            "Ryzen 9 8945HX",
            100.0,
        ),
        (
            "AMD Ryzen 9 9955HX 16-Core Processor",
            "Ryzen 9 9955HX",
            100.0,
        ),
        ("AMD Ryzen AI 7 350 w/ Radeon 860M", "Ryzen AI 7 350", 100.0),
        (
            "AMD Ryzen 5 5500U with Radeon Graphics",
            "Ryzen 5 5500U",
            105.0,
        ),
        (
            "AMD Ryzen 7 5700U with Radeon Graphics",
            "Ryzen 7 5700U",
            105.0,
        ),
        (
            "AMD Ryzen 5 1600X Six-Core Processor",
            "Ryzen 5 1600X",
            95.0,
        ),
        (
            "AMD Ryzen 7 1700X Eight-Core Processor",
            "Ryzen 7 1700X",
            95.0,
        ),
        (
            "AMD Ryzen 7 1800X Eight-Core Processor",
            "Ryzen 7 1800X",
            95.0,
        ),
        (
            "AMD Ryzen 7 2700X Eight-Core Processor",
            "Ryzen 7 2700X",
            85.0,
        ),
        (
            "AMD Ryzen Threadripper 1900X 8-Core Processor",
            "Ryzen Threadripper 1900X",
            68.0,
        ),
        (
            "AMD Ryzen Threadripper 1920X 12-Core Processor",
            "Ryzen Threadripper 1920X",
            68.0,
        ),
        (
            "AMD Ryzen Threadripper 1950X 16-Core Processor",
            "Ryzen Threadripper 1950X",
            68.0,
        ),
        (
            "AMD Ryzen Threadripper 2920X 12-Core Processor",
            "Ryzen Threadripper 2920X",
            68.0,
        ),
        (
            "AMD Ryzen Threadripper 2950X 16-Core Processor",
            "Ryzen Threadripper 2950X",
            68.0,
        ),
        (
            "AMD Ryzen Threadripper 2970WX 24-Core Processor",
            "Ryzen Threadripper 2970WX",
            68.0,
        ),
        (
            "AMD Ryzen Threadripper 2990WX 32-Core Processor",
            "Ryzen Threadripper 2990WX",
            68.0,
        ),
    ];

    /// Every part of the table, found by a brand string that names it, with
    /// its figure - and found as itself, not as another line.
    #[test]
    fn every_part_is_found_by_its_brand_string() {
        assert_eq!(BRANDS.len(), PARTS.len(), "one brand string per line");
        for (brand, name, figure) in BRANDS {
            let found = part(brand).map(|part| part.name);
            assert_eq!(found, Some(*name), "{brand}");
            assert_eq!(stated_tj_max(brand), Some(*figure), "{brand}");
        }
    }

    /// No line of the table names another: a brand string matches one part
    /// and no more.
    #[test]
    fn no_part_matches_another() {
        for part in PARTS {
            let brand = format!("AMD {} Processor", part.name);
            let matching: Vec<&str> = PARTS
                .iter()
                .filter(|other| names(&brand.split_whitespace().collect::<Vec<_>>(), other.name))
                .map(|other| other.name)
                .collect();
            assert_eq!(matching, vec![part.name], "{brand}");
        }
    }

    /// Near misses: a part whose name begins with another's, or holds it
    /// with a word between, is not that part.
    #[test]
    fn a_near_miss_is_not_the_part() {
        for brand in [
            "AMD Ryzen 7 1700 Eight-Core Processor",
            "AMD Ryzen 7 7800X 8-Core Processor",
            "AMD Ryzen 7 5700 8-Core Processor",
            "AMD Ryzen 5 9600 6-Core Processor",
            "AMD Ryzen 9 9955HX3D 16-Core Processor",
            "AMD Ryzen 9 5900XT 16-Core Processor",
            "AMD Ryzen 7 1700 w/ Radeon Graphics",
            "AMD Ryzen 5 7640U w/ Radeon 760M Graphics",
            "AMD Ryzen AI 7 PRO 350 w/ Radeon 860M",
            "AMD Ryzen 7 PRO 5850U with Radeon Graphics",
            "AMD Ryzen 7 PRO 7745 8-Core Processor",
            "AMD Ryzen 5 5500GT with Radeon Graphics",
            "AMD Ryzen Threadripper 1950 16-Core Processor",
            "AMD Ryzen Threadripper PRO 3995WX 64-Cores",
            "Intel(R) Core(TM) Ultra 7 155H",
            "",
            "   ",
        ] {
            assert_eq!(stated_tj_max(brand), None, "{brand:?}");
            assert_eq!(stated_limit(brand), None, "{brand:?}");
        }
    }

    /// White space and case of the brand string do not matter; the words do.
    #[test]
    fn white_space_and_case_do_not_matter() {
        assert_eq!(
            stated_tj_max("  amd   RYZEN 7   7800x3d  8-Core Processor "),
            Some(89.0)
        );
        assert_eq!(stated_tj_max("AMD Ryzen 77800X3D"), None);
        assert_eq!(stated_tj_max("AMD Ryzen7 7800X3D"), None);
    }

    /// The offsets of `Amd17Cpu.cs`, lines 282-289, by whole word.
    #[test]
    fn the_offset_is_the_one_of_the_early_parts() {
        for (brand, offset) in [
            ("AMD Ryzen 5 1600X Six-Core Processor", 20.0),
            ("AMD Ryzen 7 1700X Eight-Core Processor", 20.0),
            ("AMD Ryzen 7 1800X Eight-Core Processor", 20.0),
            ("AMD Ryzen 7 PRO 1700X Eight-Core Processor", 20.0),
            ("AMD Ryzen 7 2700X Eight-Core Processor", 10.0),
            ("AMD Ryzen Threadripper 1900X 8-Core Processor", 27.0),
            ("AMD Ryzen Threadripper 1950X 16-Core Processor", 27.0),
            ("AMD Ryzen Threadripper 2990WX 32-Core Processor", 27.0),
            ("AMD Ryzen 7 1700 Eight-Core Processor", 0.0),
            ("AMD Ryzen 5 1600 Six-Core Processor", 0.0),
            ("AMD Ryzen 7 2700 Eight-Core Processor", 0.0),
            ("AMD Ryzen 7 2700X3D Eight-Core Processor", 0.0),
            ("AMD Ryzen Threadripper 3990X 64-Core Processor", 0.0),
            ("AMD Ryzen Threadripper PRO 3995WX 64-Cores", 0.0),
            ("AMD Ryzen 9 5900X 12-Core Processor", 0.0),
            ("", 0.0),
        ] {
            assert!(
                (tctl_offset(brand) - offset).abs() < f32::EPSILON,
                "{brand:?}: {}",
                tctl_offset(brand)
            );
        }
    }

    /// The limit in Tctl: AMD's figure, plus the offset where a part has
    /// one. On the 2700X and the Threadripper series that is 95 °C Tctl, on
    /// the first X parts 115.
    #[test]
    fn the_offset_is_added_to_the_figure() {
        for (brand, limit) in [
            ("AMD Ryzen 7 7800X3D 8-Core Processor", 89.0),
            ("AMD Ryzen 7 5700U with Radeon Graphics", 105.0),
            ("AMD Ryzen 5 1600X Six-Core Processor", 115.0),
            ("AMD Ryzen 7 1700X Eight-Core Processor", 115.0),
            ("AMD Ryzen 7 1800X Eight-Core Processor", 115.0),
            ("AMD Ryzen 7 2700X Eight-Core Processor", 95.0),
            ("AMD Ryzen Threadripper 1900X 8-Core Processor", 95.0),
            ("AMD Ryzen Threadripper 2990WX 32-Core Processor", 95.0),
        ] {
            assert_eq!(stated_limit(brand), Some(limit), "{brand}");
        }
    }

    /// A part with an offset and no figure gets no limit: not 95 plus the
    /// offset, which would be a guess on top of an assumption.
    #[test]
    fn an_offset_without_a_figure_is_no_limit() {
        let brand = "AMD Ryzen 7 PRO 1700X Eight-Core Processor";
        assert!((tctl_offset(brand) - 20.0).abs() < f32::EPSILON);
        assert_eq!(stated_limit(brand), None);
    }
}
