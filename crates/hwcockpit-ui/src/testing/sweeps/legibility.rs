// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! What the screen reader's tree does not say: whether what is painted can
//! be reached and read (NF-013, ADR-0246) - every page, the curve
//! editor on an empty profile ([`EMPTY_PROFILE`]) and the overview with the
//! battery in its band (ADR-0276), at 200 % and in the
//! smallest window, the contrast of every painted text against what it is
//! painted on, and the type and the points of the curve's plot.
//!
//! They ask what the tests' window painted ([`Window::drawn`]) and where the
//! keyboard went ([`Window::focused`]). Each case is opened once, its page
//! answered by the made-up service, and asked as it stands.
//!
//! # The probes
//!
//! - **Past the edge** ([`past_the_edge`], WCAG 2.2 1.4.4 and 1.4.10): a
//!   painted shape whose box reaches past an edge of `main` - a shape of the
//!   page - or of the window - any other -, and which is cut off there and
//!   not by a box of its own inside it: a box of its own is a box that
//!   scrolls across or a drawing that cuts what runs past it on purpose, the
//!   plot's hatching. Asked at each of [`SIZES`].
//! - **Out of reach** ([`out_of_reach`], 2.4.11 and 2.1.1): Tab walked from
//!   where the page opens round to the first stop again, and each stop, once
//!   the window has brought it into sight, shows at least a part of itself
//!   in `main` - a stop of the page - or in the window - any other. Wholly
//!   hidden is what 2.4.11 forbids; a stop taller than what `main` shows
//!   cannot be whole in sight. Asked at each of [`SIZES`].
//! - **Contrast** ([`low_contrast`], 1.4.3): every text painted and seen,
//!   its letters over what is painted under them - the fills painted before
//!   it, down to the first opaque one, over the window's ground - at five
//!   points of the part of it that is seen, its middle and four a quarter
//!   in; the worst of the five against 4.5:1, or 3:1 for text of 24 px and
//!   more ([`LARGE_FROM`]). Left out: a text inside a control that is
//!   switched off, which 1.4.3 exempts, and the dot that parts the entries
//!   of a strip ([`PARTING`]), which says nothing. A line or a hatching
//!   under a text is not counted: only fills are grounds. Asked of every
//!   page in both themes, and of the states that paint on colour of their
//!   own ([`STATES`]).
//! - **The plot** ([`plot_findings`], 2.5.8; ADR-0072): every text painted
//!   on the curve's plot - the surface told as an application - at least
//!   `size::CAPS`, the bottom rung, after the plot's scale; every point
//!   ("Stützpunkt", a slider) at least `look::TARGET` on a side. Asked at
//!   [`PLOT_SIZES`].
//!
//! # What is known
//!
//! What a probe finds and is left to fix stands in [`KNOWN`], each entry
//! named by its gaps' entries in `docs/06-quality/accessibility.md`, with
//! the probe and the case it is found in. A case whose probe finds something
//! no entry names fails - a new gap, to be fixed or entered in that list and
//! here -, and so does an entry whose case and probe find nothing any more:
//! its gaps are closed there, and the entry leaves both lists. A gap that
//! closes in one case and not in another loses the entry of that case
//! alone.
//!
//! An entry stands for everything its probe finds in its case: a further
//! gap in the same case and probe hides behind those it names until they
//! are closed. The failures print what was found, so that an entry can be
//! read against it.

use egui::accesskit::Role;
use egui::{Color32, Key, Pos2, Rect, pos2, vec2};

use super::accessibility::PAGES;
use super::forced::over;
use super::{Drawn, Opening, SAME, Window, in_main, main_of, open_a_curve};
use crate::app::LEAST_SIZE;
use crate::look;
use crate::mock::address::{Address, Scenario};

/// A size the pages are asked at: how a case names it, the zoom, and the
/// window's size in points - at 200 % a point is two pixels, so 620 by 380
/// points is the window of 1240 by 760 pixels it opens in.
#[derive(Debug, Clone, Copy)]
struct Size {
    name: &'static str,
    zoom: f64,
    width: f32,
    height: f32,
}

/// 200 % in the window as it opens (`OPEN_SIZE` in `app.rs`), the smallest
/// window Windows lets it be made at 100 % (`LEAST_SIZE` there, a half of a
/// screen of 1920 by 1080 at 150 %), and the same at 200 %.
const SIZES: [Size; 3] = [
    Size {
        name: "200 % as it opens",
        zoom: 2.0,
        width: 620.0,
        height: 380.0,
    },
    Size {
        name: "the smallest window",
        zoom: 1.0,
        width: LEAST_SIZE.0,
        height: LEAST_SIZE.1,
    },
    Size {
        name: "the smallest window at 200 %",
        zoom: 2.0,
        width: LEAST_SIZE.0 / 2.0,
        height: LEAST_SIZE.1 / 2.0,
    },
];

/// The sizes the curve's plot is asked at: those the other sweeps ask every
/// page at (`SIZES` in `sweeps.rs`), the smallest window, and 200 % as the
/// window opens.
const PLOT_SIZES: [Size; 5] = [
    Size {
        name: "1240 by 760",
        zoom: 1.0,
        width: 1240.0,
        height: 760.0,
    },
    Size {
        name: "1600 by 900",
        zoom: 1.0,
        width: 1600.0,
        height: 900.0,
    },
    Size {
        name: "1850 by 1100",
        zoom: 1.0,
        width: 1850.0,
        height: 1100.0,
    },
    Size {
        name: "the smallest window",
        zoom: 1.0,
        width: LEAST_SIZE.0,
        height: LEAST_SIZE.1,
    },
    Size {
        name: "200 % as it opens",
        zoom: 2.0,
        width: 620.0,
        height: 380.0,
    },
];

/// How tall the window is made for the contrast probe, so that the whole
/// page is painted.
const TALL: f32 = 2400.0;

/// How many stops of the Tab key the walk takes at the most before it gives
/// up on coming round again.
const STOPS: usize = 300;

/// WCAG 2.2's contrast for text, and for large text (1.4.3).
const TEXT: f32 = 4.5;
const LARGE: f32 = 3.0;

/// Large text, in pixels: 18 points. Bold text counts as large from 14
/// points, but a painted text does not say its weight, so it is held to
/// [`TEXT`] below this.
const LARGE_FROM: f32 = 24.0;

/// The dot that parts the entries of a strip - the processor's facts -, in
/// the colour of a line: a mark that says nothing, as 1.4.3's "pure
/// decoration".
const PARTING: &str = "·";

/// The states the contrast probe asks besides the pages: the processor past
/// its throttling point, where every core's bar is amber, on the overview
/// and on its page (`--mock-scenario=throttling`, forty seconds in), the
/// curve editor with a curve on its plot, the curve editor on an empty
/// profile, whose recommended card is tinted with the accent, and the
/// overview with the battery in its band, its bar in the palette's first
/// step (ADR-0276).
const STATES: [&str; 5] = [
    "the overview at its throttling point",
    "the processor's page at its throttling point",
    "the curve editor with a curve open",
    "the curve editor on an empty profile",
    "the overview with a battery",
];

/// The empty profile the cases ask, besides the pages: a profile made by "+
/// Profil" with nothing in it, shown (ADR-0193).
const EMPTY_PROFILE: &str = "rules/profiles-and-curves on an empty profile";

/// The window's curve editor made to show an empty profile, as "+ Profil"
/// makes one: its offers drawn.
fn emptied(window: &mut Window) {
    crate::pages::curve_editor::pictured(
        &mut window.state,
        crate::pages::curve_editor::Pictured::Empty("Leer"),
    );
    window.run(2);
    let offers = window.state.speech.new_from_template();
    assert!(
        window.try_find(Role::Group, offers).is_some(),
        "the offers: {:?}",
        window.texts()
    );
}

/// What a probe asks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Probe {
    PastTheEdge,
    OutOfReach,
    Contrast,
    Plot,
}

/// What a probe finds in a case and is left: the gaps' entries in
/// `docs/06-quality/accessibility.md`, the probe, and the case.
#[derive(Debug, Clone, Copy)]
struct Known {
    gaps: &'static [&'static str],
    probe: Probe,
    case: &'static str,
}

impl Known {
    const fn of(gaps: &'static [&'static str], probe: Probe, case: &'static str) -> Self {
        Self { gaps, probe, case }
    }
}

/// What the probes find and is left to fix, by probe and in the order of
/// the list of gaps. Closing a gap deletes its entries here and its row in
/// the list - a case fails until both are done.
const KNOWN: &[Known] = &[
    // The curve's plot scaled below the rung and the target.
    Known::of(&["G-10"], Probe::Plot, "the curve's plot, 1240 by 760"),
    Known::of(
        &["G-10"],
        Probe::Plot,
        "the curve's plot, the smallest window",
    ),
    Known::of(
        &["G-10"],
        Probe::Plot,
        "the curve's plot, 200 % as it opens",
    ),
    // What is laid out on one line and runs past `main`'s edge.
    Known::of(
        &["G-14"],
        Probe::PastTheEdge,
        "rules/outputs, 200 % as it opens",
    ),
    Known::of(
        &["G-14"],
        Probe::PastTheEdge,
        "rules/outputs, the smallest window at 200 %",
    ),
    Known::of(
        &["G-15"],
        Probe::PastTheEdge,
        "hardware/cpu, the smallest window at 200 %",
    ),
    Known::of(
        &["G-15", "G-16"],
        Probe::PastTheEdge,
        "hardware/gpu/0, the smallest window at 200 %",
    ),
    Known::of(
        &["G-17"],
        Probe::PastTheEdge,
        "hardware/drives, the smallest window at 200 %",
    ),
    Known::of(
        &["G-18"],
        Probe::PastTheEdge,
        "rules/profiles-and-curves, the smallest window at 200 %",
    ),
    Known::of(
        &["G-19"],
        Probe::PastTheEdge,
        "system/service, the smallest window at 200 %",
    ),
    Known::of(
        &["G-20"],
        Probe::PastTheEdge,
        "system/logs, the smallest window at 200 %",
    ),
    Known::of(
        &["G-21"],
        Probe::PastTheEdge,
        "settings, the smallest window at 200 %",
    ),
    Known::of(
        &["G-22"],
        Probe::PastTheEdge,
        "system/info, the smallest window at 200 %",
    ),
    // Stops of the Tab key left wholly out of sight.
    Known::of(
        &["G-23"],
        Probe::OutOfReach,
        "system/logs, 200 % as it opens",
    ),
    Known::of(
        &["G-23"],
        Probe::OutOfReach,
        "system/logs, the smallest window",
    ),
    Known::of(
        &["G-20", "G-23"],
        Probe::OutOfReach,
        "system/logs, the smallest window at 200 %",
    ),
    Known::of(
        &["G-27"],
        Probe::OutOfReach,
        "hardware/gpu/0, the smallest window at 200 %",
    ),
    Known::of(
        &["G-28"],
        Probe::OutOfReach,
        "rules/profiles-and-curves, the smallest window at 200 %",
    ),
];

/// A probe's verdict on a case: nothing where what it found is what an entry
/// names, or nothing was found and no entry names the case; else why the
/// case fails.
fn verdict(probe: Probe, case: &str, found: &[String]) -> Option<String> {
    let known = KNOWN
        .iter()
        .find(|known| known.probe == probe && known.case == case);
    match (known, found.is_empty()) {
        (None, true) | (Some(_), false) => None,
        (None, false) => Some(format!(
            "{case}, {probe:?}: not in the list of gaps (docs/06-quality/accessibility.md) {found:#?}"
        )),
        (Some(known), true) => Some(format!(
            "{case}, {probe:?}: {} no longer found - close the case in the list of gaps and delete its entry in `KNOWN`",
            known.gaps.join(" and ")
        )),
    }
}

/// The window on `page` at `size`, everything it asked as it opened
/// answered.
fn opened_at(page: &str, size: Size) -> Window {
    let mut window = Opening::default()
        .page(page)
        .zoom(size.zoom)
        .size(size.width, size.height)
        .open();
    let _ = window.answer_from_mock();
    window.run(2);
    window
}

/// Every painted shape that reaches past an edge of `main` or of the window
/// and is cut off there, each once with what it is and how far it reaches.
fn past_the_edge(window: &Window) -> Vec<String> {
    past_an_edge_short_by(window, 0.0)
}

/// The same with `main`'s right edge held `short` points in from where it
/// is, for the probe's counter-check.
fn past_an_edge_short_by(window: &Window, short: f32) -> Vec<String> {
    let main = main_of(window);
    let page = Rect::from_min_max(main.min, pos2(main.max.x - short, main.max.y));
    let screen = Rect::from_min_size(Pos2::ZERO, window.size());
    let mut found: Vec<String> = window
        .drawn()
        .into_iter()
        .filter(|drawn| drawn.rect.is_positive())
        .filter_map(|drawn| {
            let room = if in_main(&drawn, main) { page } else { screen };
            let right =
                drawn.rect.max.x > room.max.x + SAME && drawn.clip.max.x >= room.max.x - SAME;
            let left =
                drawn.rect.min.x < room.min.x - SAME && drawn.clip.min.x <= room.min.x + SAME;
            (right || left).then(|| {
                format!(
                    "{:?} from {:.0} to {:.0}, the room {:.0} to {:.0}",
                    drawn.text.as_deref().unwrap_or("a shape"),
                    drawn.rect.min.x,
                    drawn.rect.max.x,
                    room.min.x,
                    room.max.x
                )
            })
        })
        .collect();
    found.sort();
    found.dedup();
    found
}

/// Every stop of the Tab key that the window leaves wholly out of sight once
/// it has brought it there, walked from where the page opens round to the
/// first stop again.
fn out_of_reach(window: &mut Window) -> Vec<String> {
    let screen = Rect::from_min_size(Pos2::ZERO, window.size());
    let mut seen: Vec<(Role, String, Rect)> = Vec::new();
    let mut found = Vec::new();
    for _ in 0..STOPS {
        window.key(Key::Tab);
        // Brought into sight a frame after the keyboard came, drawn there
        // the frame after that (`Focus::arrived_in`), and a frame to spare.
        window.run(3);
        let Some(stop) = window.focused() else {
            continue;
        };
        let at = (stop.role, stop.name.clone(), stop.rect);
        if seen.first() == Some(&at) {
            break;
        }
        seen.push(at);
        let room = if window.under(Role::Main, "").contains(&stop) {
            main_of(window)
        } else {
            screen
        };
        if !room.intersect(stop.rect).is_positive() {
            found.push(format!(
                "{:?} {:?} at {:?}, wholly outside {:?}",
                stop.role, stop.name, stop.rect, room
            ));
        }
    }
    assert!(seen.len() > 10, "a walk of {} stops: {seen:#?}", seen.len());
    found
}

/// What the page at `page` finds at every size, against [`KNOWN`].
fn reflow(page: &str) {
    reflow_as(page, page, |_| {});
}

/// The same for a state of the page, made by `ready` once the page stands
/// and named `name` in the cases.
fn reflow_as(name: &str, page: &str, ready: fn(&mut Window)) {
    let mut failures = Vec::new();
    for size in SIZES {
        let mut window = opened_at(page, size);
        ready(&mut window);
        let case = format!("{name}, {}", size.name);
        // A page that drew nothing would pass whatever its rules were.
        assert!(window.texts().len() > 10, "{case}: nothing painted");
        let edge = past_the_edge(&window);
        failures.extend(verdict(Probe::PastTheEdge, &case, &edge));
        let reach = out_of_reach(&mut window);
        failures.extend(verdict(Probe::OutOfReach, &case, &reach));
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

/// The colour under `point` for the shape at `at`: the fills painted before
/// it whose box and clip hold the point, down to the first opaque one, one
/// over the other on the window's ground `base`.
fn ground_at(drawn: &[Drawn], at: usize, point: Pos2, base: Color32) -> Color32 {
    let mut layers = Vec::new();
    for under in drawn.get(..at).unwrap_or_default().iter().rev() {
        let Some(fill) = under.fill else {
            continue;
        };
        if fill.a() == 0
            || under.picture
            || !under.rect.contains(point)
            || !under.clip.contains(point)
        {
            continue;
        }
        layers.push(fill);
        if fill.a() == 255 {
            break;
        }
    }
    layers
        .iter()
        .rev()
        .fold(base, |under, top| over(*top, under))
}

/// Every text painted and seen whose letters fall short of their contrast
/// on what they are painted on, each once with the worst ratio and where.
fn low_contrast(window: &Window) -> Vec<String> {
    let base = window.state.palette().bg;
    let drawn = window.drawn();
    let off: Vec<Rect> = window
        .widgets()
        .into_iter()
        .filter(|widget| widget.disabled)
        .map(|widget| widget.rect)
        .collect();
    let screen = Rect::from_min_size(Pos2::ZERO, window.size());
    let mut found = Vec::new();
    for (at, shape) in drawn.iter().enumerate() {
        let (Some(text), Some(ink)) = (&shape.text, shape.ink) else {
            continue;
        };
        if text.trim().is_empty()
            || text.trim() == PARTING
            || off.iter().any(|rect| rect.contains(shape.rect.center()))
        {
            continue;
        }
        let seen = shape.rect.intersect(shape.clip).intersect(screen);
        if seen.width() < 1.0 || seen.height() < 1.0 {
            continue;
        }
        let inner = seen.shrink2(vec2(seen.width() / 4.0, seen.height() / 4.0));
        let (ratio, ground) = [
            inner.center(),
            inner.left_top(),
            inner.right_top(),
            inner.left_bottom(),
            inner.right_bottom(),
        ]
        .into_iter()
        .map(|point| {
            let ground = ground_at(&drawn, at, point, base);
            (look::contrast::contrast(over(ink, ground), ground), ground)
        })
        .fold((f32::INFINITY, base), |worst, each| {
            if each.0 < worst.0 { each } else { worst }
        });
        let floor = if shape.size >= LARGE_FROM {
            LARGE
        } else {
            TEXT
        };
        if ratio < floor {
            found.push(format!(
                "{text:?} at {:?}, {:.0} px: {ratio:.2} to 1 in {ink:?} on {ground:?}",
                shape.rect.min, shape.size
            ));
        }
    }
    found.sort();
    found.dedup();
    found
}

/// The contrast of a window in the dark theme and then the light, each
/// against [`KNOWN`] under the case's name and the theme's.
fn contrast_in_both_themes(window: &mut Window, case: &str) -> Vec<String> {
    let mut failures = Vec::new();
    for (theme, dark) in [("dark", true), ("light", false)] {
        window.state.system_dark = dark;
        window.run(3);
        let found = low_contrast(window);
        failures.extend(verdict(
            Probe::Contrast,
            &format!("{case}, {theme}"),
            &found,
        ));
    }
    failures
}

/// The contrast probe of a page, as tall as it is painted whole: why it
/// fails, if it does.
fn contrast(page: &str) -> Vec<String> {
    let mut window = opened_at(
        page,
        Size {
            name: "tall",
            zoom: 1.0,
            width: 1240.0,
            height: TALL,
        },
    );
    assert!(window.texts().len() > 10, "{page}: nothing painted");
    contrast_in_both_themes(&mut window, page)
}

/// The window's made-up machine given the notebook's battery, unplugged and
/// critical, once its page stands: the battery in the overview's band
/// (ADR-0276).
fn with_a_battery(window: &mut Window) {
    window.readdress(Address {
        battery: crate::mock::address::BatteryWord::Critical,
        ..Address::PLAIN
    });
    let _ = window.answer_from_mock();
    window.run(2);
}

/// The window on a page past the processor's throttling point.
fn throttling(page: &str) -> Window {
    let mut window = Opening::default()
        .address(Address {
            scenario: Scenario::Throttling,
            ..Address::PLAIN
        })
        .page(page)
        .seconds(40)
        .size(1240.0, TALL)
        .open();
    let _ = window.answer_from_mock();
    window.run(2);
    window
}

/// The curve "CPU" on the curve editor's workbench at `size`: opened in a
/// window tall enough for its line to be pressed, then made that size.
fn plot_at(size: Size) -> Window {
    let mut window = Opening::default()
        .page("rules/profiles-and-curves")
        .zoom(size.zoom)
        .size(size.width, 1600.0)
        .open();
    let _ = window.answer_from_mock();
    open_a_curve(&mut window);
    window.resize(size.width, size.height);
    window.run(2);
    window
}

/// Every text on the curve's plot set below the bottom rung, and every
/// point smaller than a pointer's target, each once.
fn plot_findings(window: &Window) -> Vec<String> {
    let surfaces: Vec<Rect> = window
        .find_all(Role::Application)
        .into_iter()
        .map(|surface| surface.rect)
        .collect();
    assert_eq!(surfaces.len(), 1, "the plot's surface: {surfaces:?}");
    let surface = surfaces[0];
    let mut found: Vec<String> = window
        .drawn()
        .into_iter()
        .filter(|drawn| {
            drawn.text.is_some()
                && surface.contains(drawn.rect.center())
                && drawn.size < look::size::CAPS - 0.01
        })
        .map(|drawn| {
            format!(
                "{:?} at {:.2} px, the plot {:.0} wide",
                drawn.text.as_deref().unwrap_or_default(),
                drawn.size,
                surface.width()
            )
        })
        .collect();
    let points: Vec<_> = window
        .find_all(Role::Slider)
        .into_iter()
        .filter(|slider| slider.name.starts_with("Stützpunkt"))
        .collect();
    assert!(points.len() >= 2, "the curve's points: {points:#?}");
    for point in points {
        if point.rect.width() < look::TARGET - SAME || point.rect.height() < look::TARGET - SAME {
            found.push(format!(
                "{:?} hit in {:.1} by {:.1}",
                point.name,
                point.rect.width(),
                point.rect.height()
            ));
        }
    }
    found.sort();
    found.dedup();
    found
}

// The cases about the cases.

/// "every entry names a gap of the list, and a case the probes run": each
/// gap an entry names is a row of `docs/06-quality/accessibility.md`, said
/// there to be found by this sweep, and its case one the probes ask; no
/// case and probe has two entries; and every row said to be found here is
/// named by an entry.
#[test]
fn every_entry_names_a_gap_of_the_list_and_a_case_the_probes_run() {
    let list = std::fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../docs/06-quality/accessibility.md"
    ))
    .unwrap_or_else(|failure| panic!("the list of gaps: {failure}"));
    let mut cases: Vec<String> = Vec::new();
    for page in PAGES {
        for size in SIZES {
            cases.push(format!("{page}, {}", size.name));
        }
        for theme in ["dark", "light"] {
            cases.push(format!("{page}, {theme}"));
        }
    }
    for size in SIZES {
        cases.push(format!("{EMPTY_PROFILE}, {}", size.name));
    }
    for state in STATES {
        for theme in ["dark", "light"] {
            cases.push(format!("{state}, {theme}"));
        }
    }
    for size in PLOT_SIZES {
        cases.push(format!("the curve's plot, {}", size.name));
    }
    for (index, known) in KNOWN.iter().enumerate() {
        assert!(!known.gaps.is_empty(), "{known:?}");
        for gap in known.gaps {
            let row = list
                .lines()
                .find(|line| line.starts_with(&format!("| {gap} |")))
                .unwrap_or_else(|| panic!("{known:?}: no row of the list for {gap}"));
            assert!(row.contains("legibility.rs"), "{known:?}: {row}");
        }
        assert!(cases.iter().any(|case| case == known.case), "{known:?}");
        assert!(
            !KNOWN[..index]
                .iter()
                .any(|other| other.probe == known.probe && other.case == known.case),
            "{known:?} twice"
        );
    }
    // And the other way: a row said to be found here has an entry.
    for row in list
        .lines()
        .filter(|line| line.starts_with("| G-") && line.contains("legibility.rs"))
    {
        let gap = row.split('|').nth(1).unwrap_or_default().trim();
        assert!(
            KNOWN.iter().any(|known| known.gaps.contains(&gap)),
            "{gap} is said to be swept here and has no entry in `KNOWN`"
        );
    }
}

/// The probes do find what they are there for, so that their silence means
/// something - beyond the entries of [`KNOWN`], each of which fails where
/// its probe finds nothing: the service's page at 200 % as the window opens
/// fits, and held to an edge 100 points short of `main`'s, its rows reach
/// past it; the ground under a point is the fill painted there before the
/// shape, and the window's own where nothing is; and the page's ink passes
/// on its card, where ink on ink would not.
#[test]
fn the_probes_do_find_what_they_are_there_for() {
    let window = opened_at("system/service", SIZES[0]);
    assert_eq!(past_the_edge(&window), Vec::<String>::new());
    let short = past_an_edge_short_by(&window, 100.0);
    assert!(short.len() > 3, "{short:#?}");
    let palette = window.state.palette();
    let ground = palette.bg_panel;
    assert!(look::contrast::contrast(over(palette.ink, ground), ground) >= TEXT);
    assert!(look::contrast::contrast(over(palette.ink, palette.ink), palette.ink) < LARGE);
    let drawn = vec![Drawn {
        text: None,
        rect: Rect::from_min_size(pos2(0.0, 0.0), vec2(100.0, 40.0)),
        clip: Rect::from_min_size(pos2(0.0, 0.0), vec2(1240.0, 760.0)),
        fill: Some(palette.ink),
        edge: None,
        picture: false,
        origin: pos2(0.0, 0.0),
        boxed: Rect::from_min_size(pos2(0.0, 0.0), vec2(100.0, 40.0)),
        ink: None,
        line: 0.0,
        size: 0.0,
        round: false,
    }];
    assert_eq!(
        ground_at(&drawn, 1, pos2(50.0, 20.0), palette.bg),
        palette.ink
    );
    assert_eq!(
        ground_at(&drawn, 1, pos2(150.0, 20.0), palette.bg),
        palette.bg
    );
    assert_eq!(
        ground_at(&drawn, 0, pos2(50.0, 20.0), palette.bg),
        palette.bg
    );
}

// Every page the side bar leads to, at every size.

#[test]
fn the_overview_at_200_percent_and_in_the_smallest_window() {
    reflow("overview");
}

/// The overview with the battery in its band (ADR-0276), its label a stop
/// of the keyboard: unplugged and critical (`--mock-battery=critical`).
#[test]
fn the_overview_with_a_battery_at_200_percent_and_in_the_smallest_window() {
    reflow_as("overview with a battery", "overview", with_a_battery);
}

#[test]
fn the_sensors_page_at_200_percent_and_in_the_smallest_window() {
    reflow("sensors");
}

#[test]
fn the_events_page_at_200_percent_and_in_the_smallest_window() {
    reflow("events");
}

#[test]
fn the_processor_page_at_200_percent_and_in_the_smallest_window() {
    reflow("hardware/cpu");
}

#[test]
fn the_graphics_page_at_200_percent_and_in_the_smallest_window() {
    reflow("hardware/gpu/0");
}

#[test]
fn the_memory_page_at_200_percent_and_in_the_smallest_window() {
    reflow("hardware/memory");
}

#[test]
fn the_drives_page_at_200_percent_and_in_the_smallest_window() {
    reflow("hardware/drives");
}

#[test]
fn the_network_page_at_200_percent_and_in_the_smallest_window() {
    reflow("hardware/network");
}

#[test]
fn the_profiles_and_curves_page_at_200_percent_and_in_the_smallest_window() {
    reflow("rules/profiles-and-curves");
}

#[test]
fn the_empty_profile_at_200_percent_and_in_the_smallest_window() {
    reflow_as(EMPTY_PROFILE, "rules/profiles-and-curves", emptied);
}

#[test]
fn the_outputs_page_at_200_percent_and_in_the_smallest_window() {
    reflow("rules/outputs");
}

#[test]
fn the_service_s_page_at_200_percent_and_in_the_smallest_window() {
    reflow("system/service");
}

#[test]
fn the_log_page_at_200_percent_and_in_the_smallest_window() {
    reflow("system/logs");
}

#[test]
fn the_settings_page_at_200_percent_and_in_the_smallest_window() {
    reflow("settings");
}

#[test]
fn the_info_page_at_200_percent_and_in_the_smallest_window() {
    reflow("system/info");
}

// Every page the side bar leads to in both themes, and the states that
// paint on colour of their own.

#[test]
fn the_contrast_of_every_page_s_texts() {
    let failures: Vec<String> = PAGES.iter().flat_map(|page| contrast(page)).collect();
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

#[test]
fn the_contrast_of_the_overview_at_its_throttling_point() {
    let mut window = throttling("overview");
    let failures = contrast_in_both_themes(&mut window, STATES[0]);
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

#[test]
fn the_contrast_of_the_processor_s_page_at_its_throttling_point() {
    let mut window = throttling("hardware/cpu");
    let failures = contrast_in_both_themes(&mut window, STATES[1]);
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

#[test]
fn the_contrast_of_the_curve_editor_with_a_curve_open() {
    let mut window = plot_at(Size {
        name: "tall",
        zoom: 1.0,
        width: 1240.0,
        height: TALL,
    });
    let failures = contrast_in_both_themes(&mut window, STATES[2]);
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

#[test]
fn the_contrast_of_the_curve_editor_on_an_empty_profile() {
    let mut window = opened_at(
        "rules/profiles-and-curves",
        Size {
            name: "tall",
            zoom: 1.0,
            width: 1240.0,
            height: TALL,
        },
    );
    emptied(&mut window);
    let fixed = window.state.speech.new_of_kind("flat");
    assert!(
        window.texts().contains(&fixed),
        "the cards: {:?}",
        window.texts()
    );
    let failures = contrast_in_both_themes(&mut window, STATES[3]);
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

#[test]
fn the_contrast_of_the_overview_with_a_battery() {
    let mut window = opened_at(
        "overview",
        Size {
            name: "tall",
            zoom: 1.0,
            width: 1240.0,
            height: TALL,
        },
    );
    with_a_battery(&mut window);
    assert!(
        window.texts().iter().any(|text| text == "AKKU"),
        "the battery's part: {:?}",
        window.texts()
    );
    let failures = contrast_in_both_themes(&mut window, STATES[4]);
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

// The curve's plot at its sizes.

#[test]
fn the_curve_s_plot_keeps_its_type_and_its_points_at_every_size() {
    let mut failures = Vec::new();
    for size in PLOT_SIZES {
        let window = plot_at(size);
        let found = plot_findings(&window);
        failures.extend(verdict(
            Probe::Plot,
            &format!("the curve's plot, {}", size.name),
            &found,
        ));
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}
