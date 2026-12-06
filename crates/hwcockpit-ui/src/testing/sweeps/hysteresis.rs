// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The label beside the operating point on the curve editor's plot while the
//! curve holds a temperature (ADR-0120), as measured: both its lines within
//! the plot, on the side it has room on, at every instant of [`HELD`] and in
//! the four ways the window writes it; the band a quiet wash under the curve;
//! and the page not scrolling sideways while the band is drawn.
//!
//! The window opens on the curves page with the made-up machine begun on the
//! instant, "CPU" is pressed, and the model is read at each whole second
//! after it until a frame names what the curve holds - the made-up service's
//! frames, as the bridge delivers them, one frame drawn at each. What a
//! screen reader is told of the surface names the held temperature in its
//! description; the label's two lines are the texts painted on the surface;
//! the marks stand where the ring is drawn, the one circle on the surface
//! without a fill. The coordinates the plot gives the band and the ring for
//! the marks it is handed are held by `curve_plot.rs`'s tests
//! (`spans_twice_the_hysteresis_around_the_held_temperature_over_the_whole_height`,
//! `names_hysteresis_alone_with_how_far_the_reading_may_still_move`).

use egui::Rect;
use egui::accesskit::Role;

use super::super::{Drawn, Opening, Window};
use super::sideways;

/// How far two edges may be apart and still be one edge.
const SAME: f32 = 0.5;

/// The drawing's width in user units, and the room the label keeps from
/// the marks and from the drawing's right edge (`WIDTH`, `OFF_THE_MARKS`, `OFF_THE_EDGE`).
const WIDTH: f32 = 760.0;
const OFF_THE_MARKS: f32 = 14.0;
const OFF_THE_EDGE: f32 = 4.0;

/// The instants and what the curve "CPU" holds from each, in °C (held by
/// `mock/simulation.rs`).
const HELD: [(&str, f64); 8] = [
    ("2026-10-12T17:07:30Z", 62.0),
    ("2026-10-12T12:22:00Z", 68.0),
    ("2026-10-12T23:23:30Z", 69.0),
    ("2026-10-12T12:21:30Z", 70.0),
    ("2026-10-12T15:16:00Z", 71.0),
    ("2026-10-12T13:50:30Z", 71.0),
    ("2026-10-12T03:57:00Z", 72.0),
    ("2026-10-12T15:18:00Z", 73.0),
];

/// One of the four ways the window writes the label (`Writing`).
#[derive(Debug, Clone, Copy)]
struct Writing {
    english: bool,
    fahrenheit: bool,
}

/// What one look at the plot found, in points.
#[derive(Debug)]
struct Look {
    /// The surface's box, the graph's.
    surface: Rect,
    /// What the curve holds, as the surface's description says it.
    holds: f64,
    /// The label's two lines, by their words and their boxes.
    first: Drawn,
    note: Drawn,
    /// Where the marks stand: the ring's middle.
    mark: f32,
    /// The band, and where in the order painted it and the curve's points
    /// are.
    band: (usize, Drawn),
    points: Vec<usize>,
}

impl Look {
    /// The label's box, both lines.
    fn label(&self) -> Rect {
        self.first.boxed.union(self.note.boxed)
    }

    /// Whether the label lies within the plot's box, to half a point.
    fn inside(&self) -> bool {
        self.surface.expand(SAME).contains_rect(self.label())
    }

    /// Whether it stands to the left of the marks, ending at them.
    fn mirrored(&self) -> bool {
        self.label().max.x <= self.mark + SAME
    }

    /// Whether a label as wide as this one has room to the right of the
    /// marks, in the drawing's user units.
    fn fits_right(&self) -> bool {
        let scale = self.surface.width() / WIDTH;
        let mark = (self.mark - self.surface.min.x) / scale;
        let width = self.label().width() / scale;
        mark + OFF_THE_MARKS + width <= WIDTH - OFF_THE_EDGE
    }
}

/// The number after `words` in a description, as it writes it: "62", or
/// "62,5" in German.
fn number_after(said: &str, words: &str) -> Option<f64> {
    let (_, rest) = said.split_once(words)?;
    let figure: String = rest
        .chars()
        .take_while(|letter| letter.is_ascii_digit() || *letter == ',' || *letter == '.')
        .collect();
    figure.replace(',', ".").parse().ok()
}

/// One look at the plot, or nothing while no band is drawn.
fn look(window: &Window, writing: Writing) -> Option<Look> {
    let surface = window.find_all(Role::Application).into_iter().next()?;
    let said = surface.description.clone().unwrap_or_default();
    let holds = number_after(
        &said,
        if writing.english {
            "The curve holds "
        } else {
            "Die Kurve hält "
        },
    )?;
    let drawn = window.drawn();
    let on_surface = |each: &Drawn| (each.clip.min - surface.rect.min).length() < SAME;
    let texts: Vec<&Drawn> = drawn
        .iter()
        .filter(|each| on_surface(each) && each.text.is_some())
        .collect();
    let starts = if writing.english { "now " } else { "jetzt " };
    let notes = if writing.english {
        "Hysteresis"
    } else {
        "Hysterese"
    };
    let first = texts.iter().find(|each| {
        each.text
            .as_deref()
            .is_some_and(|text| text.starts_with(starts))
    })?;
    let note = texts.iter().find(|each| {
        each.text
            .as_deref()
            .is_some_and(|text| text.starts_with(notes))
    })?;
    let ring = drawn
        .iter()
        .find(|each| {
            on_surface(each)
                && each.text.is_none()
                && each.fill.is_some_and(|fill| fill.a() == 0)
                && (each.rect.width() - each.rect.height()).abs() < 1.0
                && each.rect.width() > 4.0
                && each.rect.width() < 16.0
        })?
        .rect;
    // The wash: a rectangle across the plot's inner height, filled faintly.
    let band = drawn.iter().enumerate().find(|(_, each)| {
        on_surface(each)
            && each.text.is_none()
            && each.fill.is_some_and(|fill| fill.a() > 0)
            && each.rect.height() > surface.rect.height() * 0.6
    })?;
    let points = window
        .find_all(Role::Slider)
        .into_iter()
        .filter(|slider| surface.rect.contains(slider.rect.center()))
        .filter_map(|slider| {
            drawn
                .iter()
                .rposition(|each| each.text.is_none() && each.rect.contains(slider.rect.center()))
        })
        .collect();
    Some(Look {
        surface: surface.rect,
        holds,
        first: (*first).clone(),
        note: (*note).clone(),
        mark: ring.center().x,
        band: (band.0, band.1.clone()),
        points,
    })
}

/// The four ways, German first: the window opens in it.
const WRITINGS: [Writing; 4] = [
    Writing {
        english: false,
        fahrenheit: false,
    },
    Writing {
        english: false,
        fahrenheit: true,
    },
    Writing {
        english: true,
        fahrenheit: false,
    },
    Writing {
        english: true,
        fahrenheit: true,
    },
];

/// The curves page opened on "CPU" with the made-up machine begun on
/// `instant`, in German and °C, and the first look with a band in it: the
/// model read at each whole second until a frame names what the curve
/// holds, for half a minute.
fn look_at(instant: &'static str) -> (Window, Look) {
    let mut opening = Opening::default()
        .page("rules/profiles-and-curves")
        .size(1240.0, 1200.0);
    opening.instant = instant;
    let mut window = opening.open();
    let _ = window.answer_from_mock();
    window.press(Role::Button, "CPU");
    let _ = window.answer_from_mock();
    for second in 6..30 {
        if let Some(found) = look(&window, WRITINGS[0]) {
            return (window, found);
        }
        window.pass_to(f64::from(second));
    }
    panic!("no frame named what the curve holds from {instant} on");
}

/// The same window in another writing: it draws its next frame in another
/// language or unit, from the same model - the frame names what the curve holds
/// in °C whatever the window writes, and the sensors' names follow the
/// language (`Window::frame`).
fn written(window: &mut Window, writing: Writing) -> Look {
    window.state.speech = crate::words::Speech::new(crate::words::locale::Locale::restore(
        Some(if writing.english { "en" } else { "de" }),
        Some(if writing.fahrenheit {
            "fahrenheit"
        } else {
            "celsius"
        }),
        super::super::DISPLAY,
    ));
    window.run(2);
    look(window, writing).unwrap_or_else(|| panic!("the band, written {writing:?}"))
}

/// A temperature as a writing shows it.
fn shown(celsius: f64, writing: Writing) -> f64 {
    if writing.fahrenheit {
        celsius * 9.0 / 5.0 + 32.0
    } else {
        celsius
    }
}

/// "both lines of the label stand within the plot, on the side it has room
/// on", at one instant in the four writings: the curve holding what the
/// instant says, the label's second line there, both lines within the plot's
/// box, and mirrored exactly where a label as wide as this one has no room to
/// the right of the marks. Says on which side it stood in each writing.
fn label_stands_within_the_plot(instant: &'static str, celsius: f64) -> (Window, [bool; 4]) {
    let (mut window, mut found) = look_at(instant);
    let mut sides = [false; 4];
    for (at, writing) in WRITINGS.into_iter().enumerate() {
        if at > 0 {
            found = written(&mut window, writing);
        }
        let named = format!("{writing:?}, holding {celsius} degrees ({instant})");
        assert!(
            (found.holds - shown(celsius, writing)).abs() < 0.05,
            "{named}: holds {}",
            found.holds
        );
        assert!(
            found
                .note
                .text
                .as_deref()
                .is_some_and(|note| !note.is_empty())
        );
        let label = found.label();
        assert!(
            found.inside(),
            "{named}: {:.1} over the plot's right edge, {:.1} over its left",
            label.max.x - found.surface.max.x,
            found.surface.min.x - label.min.x
        );
        assert_eq!(
            found.mirrored(),
            !found.fits_right(),
            "{named}: a box {:.1} wide beside marks at {:.1} in {:?}",
            label.width(),
            found.mark,
            found.surface
        );
        sides[at] = found.mirrored();
    }
    (window, sides)
}

/// The two instants of `HELD` at `from`, each in the four writings.
fn two_instants(from: usize) -> Vec<[bool; 4]> {
    HELD[from..from + 2]
        .iter()
        .map(|(instant, celsius)| label_stands_within_the_plot(instant, *celsius).1)
        .collect()
}

#[test]
fn both_lines_of_the_label_stand_within_the_plot_holding_62_and_68() {
    // To the right of the marks at 62 °C in every writing.
    let sides = two_instants(0);
    assert_eq!(sides[0], [false; 4]);
}

#[test]
fn both_lines_of_the_label_stand_within_the_plot_holding_69_and_70() {
    let _ = two_instants(2);
}

#[test]
fn both_lines_of_the_label_stand_within_the_plot_holding_71_and_71_again() {
    let _ = two_instants(4);
}

#[test]
fn both_lines_of_the_label_stand_within_the_plot_holding_72_and_73() {
    // Mirrored at 73 °C in every writing.
    let sides = two_instants(6);
    assert_eq!(sides[1], [true; 4]);
}

/// "the band is painted as a quiet wash under the curve, and both label lines
/// stay on the surface", at 62 °C: the band there and far from covering what
/// is under it - its fill under a fifth opaque -, painted before the curve's
/// points, which stand on its line; and the label's two lines within the
/// plot. With it "the curves page does not scroll sideways while the band is
/// drawn", the label to the right of the marks there.
#[test]
fn the_band_is_painted_as_a_quiet_wash_under_the_curve() {
    let (window, found) = look_at(HELD[0].0);
    let (at, band) = &found.band;
    let alpha = band.fill.map_or(0, |fill| fill.a());
    assert!(alpha > 0 && f32::from(alpha) < 0.2 * 255.0, "{band:?}");
    assert_eq!(found.points.len(), 5, "{found:?}");
    assert!(found.points.iter().all(|point| point > at), "{found:?}");
    assert!(found.inside(), "{found:?}");
    assert!(!found.mirrored(), "{found:?}");
    assert_eq!(sideways(&window), Vec::<String>::new());
}

/// "the curves page does not scroll sideways while the band is drawn", with
/// the label mirrored at 72 °C.
#[test]
fn the_curves_page_does_not_scroll_sideways_with_the_label_mirrored() {
    let (window, found) = look_at(HELD[6].0);
    assert!(found.mirrored(), "{found:?}");
    assert_eq!(sideways(&window), Vec::<String>::new());
}
