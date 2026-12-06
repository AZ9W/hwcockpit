// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The probes that ask every page at once: nothing scrolls sideways,
//! nothing written on a card stands against its frame, text that wraps
//! fills its room, and every page is as wide as the widest.
//!
//! They ask what the tests' window painted and told a screen reader
//! ([`Window::drawn`], [`Window::widgets`]) and what the drawing code broke
//! into lines ([`Window::wrapped`]). Each page or state is opened once, made
//! ready by the presses a person makes, and asked at every size it is
//! measured at, the window made that size as a person drags it: egui lays
//! every frame out from the size it is given, so a window made larger is the
//! window opened larger.
//!
//! # What stands for what
//!
//! - **A card** is a rectangle filled with `bg_panel`, at least 60 by 30
//!   points, painted in the page: the card's ground, which every card paints
//!   first (`components/panel.rs`), and the cells of a card that paint a
//!   ground of their own - the overview's band, a group of the processor's
//!   page. A line answers to the smallest such ground it stands on, so the
//!   cells are held to the same room as the cards.
//! - **A line of text** is a painted text: every line of a paragraph is one
//!   (`shell::text::wrapped`). Its box is the ink egui reports, which for
//!   the room a line keeps to its frame is stricter than its line box.
//! - **A mark** is a painted rectangle or circle with a fill of its own, 2 to
//!   24 points on each side, standing on its card; a glyph is a picture and a
//!   dot across a card's frame the end of a wire between two cards, both left
//!   out.
//! - **What scrolls sideways**: anything painted in the page that reaches
//!   past `main`'s right edge, anything else past the window's, and the
//!   same of every node a screen reader is told of. egui scrolls nothing
//!   sideways; what would push a box wider is drawn past an edge.
//! - **A block that wraps** is a paragraph `wrapped` broke into two lines or
//!   more, found where its first two lines are painted one under the other;
//!   its width is the width it was broken at. **Its room** reaches up to the
//!   content edge of the card it stands on (the card's edge less its border
//!   and the 14 points every card pads to, [`CARD_PAD`]), or of the page's
//!   column where it stands on none; and less whatever is drawn to its right,
//!   by a gap of `look::GAP`, in the rows its box takes. Its box takes the
//!   rows of what stands over and under it in its column, no more than 20
//!   points apart and no more than 40 in or out - the label over a hint, the
//!   ticks under it -, as a settings row holds them beside its control. A
//!   control's own words are its name ([`CONTROLS`]).

use egui::accesskit::Role;
use egui::{Rect, pos2, vec2};
use egui_kittest::kittest::Queryable;

use super::{Drawn, Opening, Window};
use crate::mock::address::{Address, Scenario, ServiceWord};
use crate::shell::text::wraps::Wrap;

/// The sizes every page is asked at: as the window opens, a wide one, and
/// one whose page is at its limit.
const SIZES: [(f32, f32); 3] = [(1240.0, 760.0), (1600.0, 900.0), (1850.0, 1100.0)];

/// How far from its card's frame a line of text has to stand, in points.
const LEAST: f32 = 6.0;

/// The largest box that still counts as a mark and not as a bar.
const MARK: f32 = 24.0;

/// How much narrower than its room a wrapped block may be.
const TOLERANCE: f32 = 24.0;

/// How far in from its edge a card's content begins: its border and the
/// 14 points of its head, the line the rows under it keep.
const CARD_PAD: f32 = 1.0 + 14.0;

/// How far two edges may be apart and still be one edge.
const SAME: f32 = 0.5;

/// The least a card is, by its ground.
const CARD_LEAST: egui::Vec2 = vec2(60.0, 30.0);

/// A page or a state of one, as a sweep opens it.
struct Case {
    /// How a finding names it.
    name: &'static str,
    /// The page, as the address names it.
    at: &'static str,
    /// The made-up service's switches.
    address: Address,
    /// How long after the made-up machine was opened it is first drawn.
    seconds: u64,
    /// What is pressed before the page draws what is measured.
    ready: fn(&mut Window),
    /// The window's height while it is made ready: tall enough for what is
    /// pressed to stand in it.
    height: f32,
}

impl Case {
    const fn page(name: &'static str, at: &'static str) -> Self {
        Self {
            name,
            at,
            address: Address::PLAIN,
            seconds: 5,
            ready: |_| {},
            height: 760.0,
        }
    }

    /// The window on the case, made ready, at the size the window opens in.
    fn open(&self) -> Window {
        self.open_in(Opening::default())
    }

    /// The same, opened as `opening` says beside the case: in a theme, in
    /// a contrast theme (`forced`).
    fn open_in(&self, opening: Opening) -> Window {
        let mut window = opening
            .address(self.address)
            .seconds(self.seconds)
            .page(self.at)
            .size(1240.0, self.height)
            .open();
        let _ = window.answer_from_mock();
        (self.ready)(&mut window);
        let _ = window.answer_from_mock();
        window.resize(1240.0, 760.0);
        window
    }
}

/// `main`, as a screen reader is told it.
fn main_of(window: &Window) -> Rect {
    window.find(Role::Main, "").rect
}

/// The page's column in `main` (`regions` in `shell.rs`): `main` less its
/// padding of `look::SPACE[7]` and its scroll bar's room, no wider than
/// `look::PAGE_WIDTH_WIDE` - or `look::PAGE_WIDTH` for the first-run setup,
/// which takes the window without the side bar -, in the middle.
fn column_of(main: Rect) -> Rect {
    let padding = crate::look::SPACE[7];
    let inner = Rect::from_min_max(
        pos2(main.min.x + padding, main.min.y),
        pos2(main.max.x - crate::shell::GUTTER - padding, main.max.y),
    );
    let limit = if main.min.x < 1.0 {
        crate::look::PAGE_WIDTH
    } else {
        crate::look::PAGE_WIDTH_WIDE
    };
    let width = inner.width().min(limit);
    let left = inner.min.x + (inner.width() - width) / 2.0;
    Rect::from_min_max(pos2(left, inner.min.y), pos2(left + width, inner.max.y))
}

/// Whether a shape is painted in the page: cut off at `main` or at a box
/// inside it.
fn in_main(drawn: &Drawn, main: Rect) -> bool {
    drawn.clip.min.x >= main.min.x - SAME
        && drawn.clip.max.x <= main.max.x + SAME
        && drawn.clip.min.y >= main.min.y - SAME
        && drawn.clip.max.y <= main.max.y + SAME
}

/// What reaches past `edge`, the right edge of `main` for what the page holds,
/// or past the window's for anything else - each with where it ends.
fn sideways_past(window: &Window, edge: f32) -> Vec<String> {
    let main = main_of(window);
    let window_edge = window.size().x;
    let mut wide = Vec::new();
    for drawn in window.drawn() {
        let limit = if in_main(&drawn, main) {
            edge
        } else {
            window_edge
        };
        if drawn.rect.is_positive() && drawn.rect.max.x > limit + SAME {
            wide.push(format!(
                "painted {:?} to {:.1}, past {limit}",
                drawn.text.as_deref().unwrap_or("a shape"),
                drawn.rect.max.x
            ));
        }
    }
    let held = window.under(Role::Main, "");
    for widget in window.widgets() {
        let limit = if held.contains(&widget) {
            edge
        } else {
            window_edge
        };
        if widget.rect.is_positive() && widget.rect.max.x > limit + SAME {
            wide.push(format!(
                "told {:?} {:?} to {:.1}, past {limit}",
                widget.role, widget.name, widget.rect.max.x
            ));
        }
    }
    wide
}

/// The same with `main`'s own edge.
fn sideways(window: &Window) -> Vec<String> {
    sideways_past(window, main_of(window).max.x)
}

/// The grounds of `bg_panel` the window painted, at least a card's size;
/// `in_page`, only those painted in the page's column.
fn grounds(window: &Window, in_page: bool) -> Vec<Rect> {
    let main = main_of(window);
    let ground = window.state.palette().bg_panel;
    window
        .drawn()
        .into_iter()
        .filter(|drawn| {
            drawn.fill == Some(ground)
                && drawn.rect.width() >= CARD_LEAST.x
                && drawn.rect.height() >= CARD_LEAST.y
                && (!in_page
                    || (in_main(drawn, main)
                        && drawn.rect.min.x > main.min.x
                        && drawn.rect.max.x < main.max.x))
        })
        .map(|drawn| drawn.rect)
        .collect()
}

/// The page's cards.
fn cards(window: &Window) -> Vec<Rect> {
    grounds(window, true)
}

/// The smallest card a box stands on, by its middle.
fn card_of(cards: &[Rect], rect: Rect) -> Option<Rect> {
    cards
        .iter()
        .copied()
        .filter(|card| card.contains(rect.center()))
        .min_by(|a, b| a.area().total_cmp(&b.area()))
}

/// What the probe of the cards' frames found on a page: how many cards, lines
/// of text and marks it asked, and what stands closer than [`LEAST`] to its
/// card's frame.
#[derive(Debug, Default)]
struct Framed {
    cards: usize,
    lines: usize,
    marks: usize,
    close: Vec<String>,
}

/// Every line of text and every mark on these cards, asked for its
/// distance to the frame of the card it stands on.
fn close_on(window: &Window, cards: &[Rect]) -> Framed {
    let main = main_of(window);
    let mut found = Framed {
        cards: cards.len(),
        ..Framed::default()
    };
    let mut close = Vec::new();
    let mut ask = |what: String, rect: Rect, card: Rect| {
        for (side, room) in [
            ("left", rect.min.x - card.min.x),
            ("right", card.max.x - rect.max.x),
            ("top", rect.min.y - card.min.y),
            ("bottom", card.max.y - rect.max.y),
        ] {
            if room < LEAST {
                close.push(format!("{what} {room:.1} from the {side} of {card:?}"));
            }
        }
    };
    for drawn in window.drawn() {
        if !in_main(&drawn, main) || drawn.rect.width() < 2.0 || drawn.rect.height() < 2.0 {
            continue;
        }
        let Some(card) = card_of(cards, drawn.rect) else {
            continue;
        };
        if let Some(text) = &drawn.text {
            if text.trim().is_empty() {
                continue;
            }
            found.lines += 1;
            ask(format!("{text:?}"), drawn.rect, card);
        } else if drawn.fill.is_some_and(|fill| fill.a() > 0)
            && !drawn.picture
            && drawn.rect.width() <= MARK
            && drawn.rect.height() <= MARK
            // A dot across the frame joins two cards: the wires' ends of
            // the outputs page, left out.
            && card.contains_rect(drawn.rect)
        {
            found.marks += 1;
            ask(format!("a mark at {:?}", drawn.rect), drawn.rect, card);
        }
    }
    found.close = close;
    found
}

/// What [`narrow_text`] found: the blocks that wrap, and those narrower than
/// their room by more than [`TOLERANCE`].
#[derive(Debug, Default)]
struct Narrow {
    wrapped: usize,
    narrow: Vec<String>,
}

/// The roles whose words are a control's own: a control's own words are
/// its name.
const CONTROLS: [Role; 9] = [
    Role::Button,
    Role::Link,
    Role::ComboBox,
    Role::Tab,
    Role::ListBoxOption,
    Role::MenuItem,
    Role::Switch,
    Role::RadioButton,
    Role::CheckBox,
];

/// The paragraphs of `wraps` the window painted, each asked whether it was
/// broken narrower than its room.
fn narrow_of(window: &Window, wraps: &[Wrap]) -> Narrow {
    let drawn = window.drawn();
    let widgets = window.widgets();
    // A dialog's box is a card as well: it is painted on `bg_panel`.
    let cards = grounds(window, false);
    let column = column_of(main_of(window)).max.x;
    let texts: Vec<&Drawn> = drawn.iter().filter(|each| each.text.is_some()).collect();
    // What stands in a column: each line of text by where its line box
    // begins, each control or label a screen reader is told of by its box.
    let pieces: Vec<(f32, Rect)> = texts
        .iter()
        .map(|each| (each.origin.x, each.rect))
        .chain(
            widgets
                .iter()
                .filter(|each| each.rect.is_positive() && each.rect.height() <= 40.0)
                .map(|each| (each.rect.min.x, each.rect)),
        )
        .collect();
    let mut found = Narrow::default();
    for wrap in wraps {
        let [first, second, ..] = wrap.lines.as_slice() else {
            continue;
        };
        for under in texts
            .iter()
            .filter(|each| each.text.as_deref() == Some(second.as_str()))
        {
            let Some(over) = texts.iter().find(|each| {
                each.text.as_deref() == Some(first.as_str())
                    && each.origin.y < under.origin.y
                    && under.origin.y - each.origin.y < 2.0 * under.rect.height() + 8.0
                    && (each.origin.x - wrap.first - under.origin.x).abs() <= 1.0
            }) else {
                continue;
            };
            if widgets.iter().any(|widget| {
                CONTROLS.contains(&widget.role) && widget.rect.contains_rect(over.rect)
            }) {
                continue;
            }
            found.wrapped += 1;
            let line = under.origin.y - over.origin.y;
            #[expect(clippy::cast_precision_loss, reason = "a few lines")]
            let block = Rect::from_min_max(
                pos2(under.origin.x, over.rect.min.y),
                pos2(
                    under.origin.x + wrap.width,
                    over.rect.min.y + line * wrap.lines.len() as f32,
                ),
            );
            // The rows its box takes (at the head of this file).
            let near = |left: f32| (left - block.min.x).abs() <= 40.0;
            let mut top = block.min.y;
            while let Some(above) = pieces.iter().find(|(left, rect)| {
                near(*left) && rect.min.y < top - 1.0 && rect.max.y > top - 20.0
            }) {
                top = above.1.min.y;
            }
            let mut bottom = block.max.y;
            while let Some(below) = pieces.iter().find(|(left, rect)| {
                near(*left) && rect.max.y > bottom + 1.0 && rect.min.y < bottom + 20.0
            }) {
                bottom = below.1.max.y;
            }
            let rows = |rect: Rect| rect.min.y.max(top) < rect.max.y.min(bottom) - 1.0;
            let mut room = card_of(&cards, block).map_or(column, |card| card.max.x - CARD_PAD);
            let mut beside = None;
            for other in drawn
                .iter()
                .map(|each| each.rect)
                .chain(widgets.iter().map(|widget| widget.rect))
            {
                if other.is_positive()
                    && other.min.x >= block.max.x - 1.0
                    && other.min.x - crate::look::GAP < room
                    && rows(other)
                {
                    room = other.min.x - crate::look::GAP;
                    beside = Some(other);
                }
            }
            if room - block.max.x > TOLERANCE {
                found.narrow.push(format!(
                    "{first:?} ({} lines) broken at {:.1}, room {:.1}{}",
                    wrap.lines.len(),
                    wrap.width,
                    room - block.min.x,
                    beside.map_or(String::new(), |rect| format!(", beside {rect:?}")),
                ));
            }
        }
    }
    found
}

/// The paragraphs the last frame broke, asked.
fn narrow_text(window: &Window) -> Narrow {
    narrow_of(window, window.wrapped())
}

/// Every probe that asks this case: at the size the window opens in, the
/// page's width where `layout` and the cards' frames where `card_inset`; at
/// each of [`SIZES`], the wrapped text, and nothing scrolling sideways
/// there either.
fn sweep(case: &Case, card_inset: bool, layout: bool) {
    let mut window = case.open();
    let name = case.name;
    let mut failures = Vec::new();
    if layout {
        let wide = sideways(&window);
        if !wide.is_empty() {
            failures.push(format!(
                "{name}: boxes wider than the window gives them {wide:#?}"
            ));
        }
    }
    if card_inset {
        let found = close_on(&window, &cards(&window));
        // A page without a card, or cards without a word, would pass
        // whatever the page did.
        if found.cards == 0 || found.lines == 0 || !found.close.is_empty() {
            failures.push(format!(
                "{name}: text closer than {LEAST} to its card's frame {found:#?}"
            ));
        }
    }
    for (width, height) in SIZES {
        window.resize(width, height);
        // A page that drew nothing would pass whatever its rules were.
        let lines = window.texts().len();
        if lines <= 10 {
            failures.push(format!("{name} at {width} by {height}: {lines} lines"));
        }
        let found = narrow_text(&window);
        if !found.narrow.is_empty() {
            failures.push(format!(
                "{name} at {width} by {height}: wrapped text narrower than its room {:#?}",
                found.narrow
            ));
        }
        let wide = sideways(&window);
        if !wide.is_empty() {
            failures.push(format!(
                "{name} at {width} by {height}: boxes wider than the window gives them {wide:#?}"
            ));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

// Every page the side bar leads to.

#[test]
fn the_overview() {
    sweep(&Case::page("the overview", "overview"), true, true);
}

/// The overview with the battery in its band (ADR-0276): unplugged, its
/// time left under its state (`--mock-battery=discharging`).
#[test]
fn the_overview_with_a_battery() {
    sweep(
        &Case {
            address: Address {
                battery: crate::mock::address::BatteryWord::Discharging,
                ..Address::PLAIN
            },
            ..Case::page("the overview with a battery", "overview")
        },
        true,
        true,
    );
}

#[test]
fn the_sensors_page() {
    sweep(&Case::page("the sensors page", "sensors"), true, true);
}

#[test]
fn the_events_page() {
    sweep(&Case::page("the events page", "events"), true, true);
}

#[test]
fn the_processor_page() {
    sweep(
        &Case::page("the processor page", "hardware/cpu"),
        true,
        true,
    );
}

#[test]
fn the_graphics_page() {
    sweep(
        &Case::page("the graphics page", "hardware/gpu/0"),
        true,
        true,
    );
}

#[test]
fn the_memory_page() {
    sweep(
        &Case::page("the memory page", "hardware/memory"),
        true,
        true,
    );
}

#[test]
fn the_drives_page() {
    sweep(
        &Case::page("the drives page", "hardware/drives"),
        true,
        true,
    );
}

#[test]
fn the_network_page() {
    sweep(
        &Case::page("the network page", "hardware/network"),
        true,
        true,
    );
}

#[test]
fn the_profiles_and_curves_page() {
    sweep(
        &Case::page("the profiles and curves page", "rules/profiles-and-curves"),
        true,
        true,
    );
}

#[test]
fn the_outputs_page() {
    sweep(
        &Case::page("the outputs' page", "rules/outputs"),
        true,
        true,
    );
}

#[test]
fn the_service_s_page() {
    sweep(
        &Case::page("the service's page", "system/service"),
        true,
        true,
    );
}

#[test]
fn the_log_page() {
    sweep(&Case::page("the log page", "system/logs"), true, true);
}

#[test]
fn the_settings_page() {
    sweep(&Case::page("the settings page", "settings"), true, true);
}

#[test]
fn the_info_page() {
    sweep(&Case::page("the info page", "system/info"), true, true);
}

// The states asked besides the pages, and the pages opened further, each
// made ready by the presses a person makes.

/// The line of the first output's row on the control page: a button as wide
/// as the card that opens and closes it.
fn open_an_output(window: &mut Window) {
    let line = window
        .find_all(Role::Button)
        .into_iter()
        .find(|each| each.expanded == Some(false) && each.rect.width() > 600.0)
        .unwrap_or_else(|| panic!("a row to open"));
    window.press_at(line.rect.center());
    let _ = window.answer_from_mock();
    assert_eq!(
        window.find_all(Role::Slider).len(),
        2,
        "the open row's two sliders"
    );
}

/// The curve "CPU" on the workbench, every section of its settings open.
fn open_a_curve(window: &mut Window) {
    window.press(Role::Button, "CPU");
    let _ = window.answer_from_mock();
    assert!(
        window
            .try_find(Role::Slider, "Stützpunkt 1 von 5")
            .is_some()
    );
    unfold_every_section(window);
}

/// Every section of a curve's settings under its graph opened, the keyboard on
/// each shut band and Enter, as a person opens them - wherever the band stands
/// in the window (ADR-0275).
fn unfold_every_section(window: &mut Window) {
    let speech = window.state.speech;
    let mut headings = vec![
        speech.fans_of_curve(),
        speech.source(),
        speech.behaviour(),
        speech.limits(),
        speech.right_now_heading(),
    ];
    headings.extend(
        ["graph", "linear", "flat", "mix", "trigger", "sync", "auto"]
            .iter()
            .map(|kind| speech.curve_kind(kind)),
    );
    let shut: Vec<String> = window
        .find_all(Role::Button)
        .into_iter()
        .filter(|band| band.expanded == Some(false) && headings.contains(&band.name.as_str()))
        .map(|band| band.name)
        .collect();
    for name in shut {
        window.get_by_role_and_label(Role::Button, &name).focus();
        window.step();
        window.key(egui::Key::Enter);
        window.run(1);
        assert_eq!(
            window.find(Role::Button, &name).expanded,
            Some(true),
            "{name}"
        );
    }
}

/// The custom sensor "CPU gemittelt" on the workbench.
fn open_a_custom_sensor(window: &mut Window) {
    let at = window
        .find_all(Role::Button)
        .into_iter()
        .find(|each| each.name.contains("CPU gemittelt"))
        .unwrap_or_else(|| panic!("the custom sensor's line"))
        .rect
        .center();
    window.press_at(at);
    let _ = window.answer_from_mock();
    assert!(window.try_find(Role::Heading, "CPU gemittelt").is_some());
}

/// A sensor picked on the sensors page, every kind unfolded first
/// (ADR-0194).
fn pick(window: &mut Window, sensor: &str) {
    window.press(Role::Button, "Alle aufklappen");
    window.press(Role::Button, sensor);
    let _ = window.answer_from_mock();
    assert!(window.state.sensors.picked.is_some(), "{sensor} picked");
}

/// The palette's first line that names `row`, pressed after `word` was
/// typed into it.
fn command(window: &mut Window, word: &str, row: &str) {
    window.press(Role::Button, "Suchen oder Befehl …");
    window.type_text(word);
    let at = window
        .find_all(Role::ListBoxOption)
        .into_iter()
        .find(|each| each.name.contains(row))
        .unwrap_or_else(|| panic!("a line with {row:?}"))
        .rect
        .center();
    window.press_at(at);
    let _ = window.answer_from_mock();
    window.run(2);
}

/// The panel's button, there once the made-up service has gone.
fn the_panel_stands(window: &mut Window) {
    assert!(
        window.try_find(Role::Button, "Dienst starten").is_some(),
        "the panel's button"
    );
}

#[test]
fn the_control_page_with_an_output_open() {
    sweep(
        &Case {
            ready: open_an_output,
            height: 1600.0,
            ..Case::page("the control page with an output open", "rules/outputs")
        },
        true,
        true,
    );
}

#[test]
fn the_curve_editor_with_a_curve_open() {
    sweep(
        &Case {
            ready: open_a_curve,
            ..Case::page(
                "the curve editor with a curve open",
                "rules/profiles-and-curves",
            )
        },
        false,
        true,
    );
}

#[test]
fn the_curve_editor_with_a_custom_sensor_open() {
    sweep(
        &Case {
            ready: open_a_custom_sensor,
            height: 1600.0,
            ..Case::page(
                "the curve editor with a custom sensor open",
                "rules/profiles-and-curves",
            )
        },
        false,
        false,
    );
}

#[test]
fn the_sensors_page_with_a_sensor_picked() {
    // CPUTIN picked; the one sensor whose card is asked most of is Ethernet
    // Data In.
    sweep(
        &Case {
            ready: |window| pick(window, "CPUTIN"),
            height: 2600.0,
            ..Case::page("the sensors page with a sensor picked", "sensors")
        },
        false,
        false,
    );
    sweep(
        &Case {
            ready: |window| pick(window, "Ethernet Data In"),
            height: 4000.0,
            ..Case::page("the sensors page with Ethernet Data In picked", "sensors")
        },
        true,
        false,
    );
}

#[test]
fn the_service_s_page_without_an_installed_service() {
    sweep(
        &Case {
            address: Address {
                service: ServiceWord::Missing,
                ..Address::PLAIN
            },
            ..Case::page(
                "the service's page without an installed service",
                "system/service",
            )
        },
        false,
        false,
    );
}

#[test]
fn the_service_s_page_with_the_service_disabled() {
    sweep(
        &Case {
            address: Address {
                service: ServiceWord::Disabled,
                ..Address::PLAIN
            },
            ..Case::page(
                "the service's page with the service disabled",
                "system/service",
            )
        },
        false,
        false,
    );
}

#[test]
fn the_control_page_with_an_output_taken_by_another_program() {
    sweep(
        &Case {
            address: Address {
                scenario: Scenario::Limited,
                ..Address::PLAIN
            },
            ..Case::page(
                "the control page with an output taken by another program",
                "rules/outputs",
            )
        },
        false,
        false,
    );
}

#[test]
fn the_drives_page_with_a_drive_that_answers_nothing() {
    sweep(
        &Case {
            address: Address {
                scenario: Scenario::Limited,
                ..Address::PLAIN
            },
            ..Case::page(
                "the drives page with a drive that answers nothing",
                "hardware/drives",
            )
        },
        false,
        false,
    );
}

#[test]
fn the_connection_panel() {
    sweep(
        &Case {
            address: Address {
                scenario: Scenario::Offline,
                ..Address::PLAIN
            },
            seconds: 8,
            ready: the_panel_stands,
            ..Case::page("the connection panel", "overview")
        },
        false,
        false,
    );
}

#[test]
fn the_service_s_page_without_its_service() {
    sweep(
        &Case {
            address: Address {
                scenario: Scenario::Offline,
                ..Address::PLAIN
            },
            seconds: 8,
            ready: the_panel_stands,
            ..Case::page("the service's page without its service", "system/service")
        },
        false,
        false,
    );
}

#[test]
fn the_question_before_the_service_is_stopped() {
    sweep(
        &Case {
            ready: |window| {
                window.press(Role::Button, "Dienst beenden …");
                assert!(window.try_find(Role::Button, "Dienst beenden").is_some());
            },
            ..Case::page(
                "the question before the service is stopped",
                "system/service",
            )
        },
        false,
        false,
    );
}

#[test]
fn the_question_before_the_service_is_restarted() {
    sweep(
        &Case {
            ready: |window| {
                window.press(Role::Button, "Dienst neu starten …");
                assert!(
                    window
                        .try_find(Role::Button, "Dienst neu starten")
                        .is_some()
                );
            },
            ..Case::page(
                "the question before the service is restarted",
                "system/service",
            )
        },
        false,
        false,
    );
}

#[test]
fn the_question_after_a_curve_was_applied() {
    sweep(
        &Case {
            ready: |window| {
                open_a_curve(window);
                window
                    .get_by_role_and_label(Role::Slider, "Stützpunkt 3 von 5")
                    .focus();
                window.step();
                window.key(egui::Key::ArrowUp);
                window.key(egui::Key::Tab);
                window.run(2);
                window.press(Role::Button, window.state.speech.apply());
                let _ = window.answer_from_mock();
                window.run(3);
                assert!(
                    !window.find_all(Role::AlertDialog).is_empty(),
                    "the question"
                );
            },
            height: 1200.0,
            ..Case::page(
                "the question after a curve was applied",
                "rules/profiles-and-curves",
            )
        },
        false,
        false,
    );
}

#[test]
fn the_hardware_report_s_dialog() {
    sweep(
        &Case {
            ready: |window| {
                window.press(Role::Button, "Bericht erzeugen …");
                for _ in 0..8 {
                    let _ = window.answer_from_mock();
                    if window.try_find(Role::Button, "Speichern unter …").is_some() {
                        break;
                    }
                    let later = window.time() + 1.0;
                    window.run_to(later);
                }
                assert!(window.try_find(Role::Button, "Speichern unter …").is_some());
            },
            height: 2400.0,
            ..Case::page("the hardware report's dialog", "settings")
        },
        false,
        false,
    );
}

#[test]
fn the_calibration_s_dialog() {
    sweep(
        &Case {
            ready: |window| {
                command(window, "kalibrieren", "kalibrieren …");
                assert!(window.try_find(Role::Button, "Messung starten").is_some());
            },
            ..Case::page("the calibration's dialog", "rules/outputs")
        },
        false,
        false,
    );
}

#[test]
fn the_setup_s_third_step() {
    sweep(
        &Case {
            ready: |window| {
                command(window, "Einrichtung", "Einrichtung");
                window.press(Role::Button, "Weiter");
                let _ = window.answer_from_mock();
                for _ in 0..12 {
                    if window.try_find(Role::Button, "Überspringen").is_none() {
                        break;
                    }
                    window.press(Role::Button, "Überspringen");
                    let _ = window.answer_from_mock();
                }
                window.press(Role::Button, "Weiter");
                let _ = window.answer_from_mock();
                assert!(
                    window
                        .texts()
                        .iter()
                        .any(|text| text == "Wie soll dein Rechner klingen?")
                );
            },
            height: 2000.0,
            ..Case::page("the setup's third step", "overview")
        },
        false,
        false,
    );
}

/// The card that holds the painted text `said`, and everything painted on
/// it in the page.
fn card_with(window: &Window, said: &str) -> (Rect, Vec<Drawn>) {
    let cards = cards(window);
    let main = main_of(window);
    let drawn: Vec<Drawn> = window
        .drawn()
        .into_iter()
        .filter(|each| in_main(each, main))
        .collect();
    let at = drawn
        .iter()
        .find(|each| each.text.as_deref() == Some(said))
        .unwrap_or_else(|| panic!("{said:?} painted"))
        .rect;
    let card = card_of(&cards, at).unwrap_or_else(|| panic!("{said:?} on a card"));
    let on: Vec<Drawn> = drawn
        .into_iter()
        .filter(|each| card.contains_rect(each.rect.intersect(card)) && card.intersects(each.rect))
        .collect();
    (card, on)
}

/// Where a painted text's line begins, by its words.
fn line_of(on: &[Drawn], said: &str) -> f32 {
    on.iter()
        .find(|each| each.text.as_deref() == Some(said))
        .unwrap_or_else(|| panic!("{said:?} on the card"))
        .origin
        .x
}

/// Where a chart on the card begins: the box its axis' words are cut off
/// at, the plot's.
fn chart_of(on: &[Drawn], card: Rect) -> f32 {
    on.iter()
        .filter(|each| each.text.is_some() && each.clip.min.x >= card.min.x - SAME)
        .map(|each| each.clip.min.x)
        .fold(f32::INFINITY, f32::min)
}

/// The words of a chart's caption: drawn where the hour holds more readings
/// than the chart has pixels, as the made-up hour always does.
const CAPTION: &str = "Spanne je Bildpunkt";

/// The card of the one sensor: everything on it begins where the card's name
/// does. Ethernet Data In picked, the glyph that begins the card's name, the
/// sensor's name, the reading, the chart and the caption of its band on one
/// line, half a point at most apart ([`SAME`]). The padding under the caption
/// is no box; what stands under it is the picture `sensors-picked-dark`'s.
#[test]
fn the_card_of_the_one_sensor_begins_everything_where_its_name_does() {
    let mut window = Opening::default()
        .page("sensors")
        .size(1240.0, 4000.0)
        .open();
    let _ = window.answer_from_mock();
    pick(&mut window, "Ethernet Data In");
    let (card, on) = card_with(&window, "Sensordetails");
    let head = on
        .iter()
        .filter(|each| each.text.is_none() && each.picture)
        .filter(|each| each.rect.width() <= MARK && each.rect.height() <= MARK)
        .map(|each| each.rect)
        .min_by(|a, b| a.min.y.total_cmp(&b.min.y))
        .unwrap_or_else(|| panic!("the glyph of the card's name"));
    let reading = on
        .iter()
        .filter(|each| each.text.is_some())
        .max_by(|a, b| a.rect.height().total_cmp(&b.rect.height()))
        .unwrap_or_else(|| panic!("the reading"));
    let line = head.min.x;
    let found = [
        ("the sensor's name", line_of(&on, "Ethernet Data In")),
        ("the reading", reading.origin.x),
        ("the chart", chart_of(&on, card)),
        ("the caption of the band", line_of(&on, CAPTION)),
    ];
    for (what, left) in found {
        assert!(
            (left - line).abs() <= SAME,
            "{what}: {left} in, the line at {line}"
        );
    }
    assert!(
        (line - card.min.x - CARD_PAD).abs() <= SAME,
        "{line} in {card:?}"
    );
}

/// The same, "the sentence in place of the hour begins there as well":
/// the made-up wireless interface reports nothing, so its hour is empty.
#[test]
fn the_sentence_in_place_of_the_hour_begins_there_as_well() {
    let mut window = Opening::default()
        .page("sensors")
        .size(1240.0, 4000.0)
        .open();
    let _ = window.answer_from_mock();
    pick(&mut window, "WLAN Data In");
    let (card, on) = card_with(&window, "Sensordetails");
    let sentence = line_of(
        &on,
        "Für diesen Sensor hat der Dienst noch nichts aufgezeichnet.",
    );
    let name = line_of(&on, "WLAN Data In");
    assert!((sentence - name).abs() <= SAME, "{sentence} against {name}");
    assert!(
        (name - card.min.x - CARD_PAD).abs() <= SAME,
        "{name} in {card:?}"
    );
}

/// "a chart that runs to the edge of its card still pads its own foot": on
/// the network page's card of the Ethernet interface, the chart a border in
/// from the card's outer edge, and the caption under it 13 points in - the 12
/// of its own and that border.
#[test]
fn a_chart_that_runs_to_the_edge_of_its_card_still_pads_its_own_foot() {
    let mut window = Opening::default()
        .page("hardware/network")
        .size(1240.0, 1400.0)
        .open();
    let _ = window.answer_from_mock();
    let (card, on) = card_with(&window, "Intel(R) 82579V Gigabit Network Connection");
    let chart = chart_of(&on, card) - card.min.x;
    let caption = line_of(&on, CAPTION) - card.min.x;
    assert!((chart - 1.0).abs() <= SAME, "the chart {chart} in");
    assert!((caption - 13.0).abs() <= SAME, "the caption {caption} in");
}

/// Where the page's cards stand taken together, the leftmost left edge and
/// the rightmost right one: every rectangle with a fill the page paints, at
/// least 60 points wide, inside `main`'s padding - so that the curve editor's
/// empty columns count by the bands of their heads.
fn cards_across(window: &Window) -> (f32, f32) {
    let main = main_of(window);
    let inside = Rect::from_min_max(
        pos2(main.min.x + 1.0, main.min.y),
        pos2(main.max.x - crate::shell::GUTTER - 1.0, main.max.y),
    );
    window
        .drawn()
        .into_iter()
        .filter(|each| {
            in_main(each, main)
                && each.fill.is_some_and(|fill| fill.a() > 0)
                && each.rect.width() >= 60.0
                && each.rect.min.x >= inside.min.x
                && each.rect.max.x <= inside.max.x
        })
        .fold((f32::INFINITY, f32::NEG_INFINITY), |(left, right), each| {
            (left.min(each.rect.min.x), right.max(each.rect.max.x))
        })
}

/// How far a card's edge may stand from the column's: half a point, and the
/// half a point a card's ground is put on whole pixels by (`shell::snapped`).
const SNAPPED: f32 = SAME + 0.5;

/// "every page the side bar leads to is 1600 px wide and stands in the
/// middle", at one size: the side bar walked from its first entry to its last
/// by presses, and on each page its cards reaching both edges of a column
/// `width` wide with `margin` on either side of it in `main` - the window
/// less the side bar, `main`'s padding and its scroll bar's room; and nothing
/// scrolls sideways.
fn every_page_is_as_wide_as_the_widest(width: f32, height: f32, column: f32, margin: f32) {
    let mut window = Opening::default().size(width, height).open();
    let _ = window.answer_from_mock();
    let links: Vec<String> = window
        .under(Role::Navigation, "Hauptnavigation")
        .into_iter()
        .filter(|each| each.role == Role::Link)
        .map(|each| each.name)
        .collect();
    // Thirteen pages and one per graphics unit, of which the made-up
    // machine has one.
    assert!(links.len() >= 14, "{links:?}");
    let mut seen = Vec::new();
    for link in &links {
        window.press(Role::Link, link);
        let _ = window.answer_from_mock();
        window.run(2);
        let page = window.state.route.page();
        assert!(!seen.contains(&page), "{link}: {page:?} twice");
        seen.push(page);
        let main = main_of(&window);
        let from = main.min.x + crate::look::SPACE[7];
        let (left, right) = cards_across(&window);
        assert!(
            (right - left - column).abs() <= SNAPPED,
            "{link} at {width}: {:.1} wide, not {column}",
            right - left
        );
        assert!(
            (left - from - margin).abs() <= SNAPPED,
            "{link} at {width}: {:.1} left of it",
            left - from
        );
        let to = main.max.x - crate::shell::GUTTER - crate::look::SPACE[7];
        assert!(
            (to - right - margin).abs() <= SNAPPED,
            "{link} at {width}: {:.1} right of it",
            to - right
        );
        assert_eq!(sideways(&window), Vec::<String>::new(), "{link} at {width}");
    }
}

#[test]
fn every_page_the_side_bar_leads_to_is_1600_wide_and_in_the_middle_at_1850_by_1100() {
    // 1602 of room, less the scroll bar's 15: 1587, with no margin left.
    every_page_is_as_wide_as_the_widest(1850.0, 1100.0, 1587.0, 0.0);
}

#[test]
fn every_page_the_side_bar_leads_to_is_1600_wide_and_in_the_middle_at_3440_by_1300() {
    // 3192 of room, less the scroll bar's 15: the limit, and 788.5 on
    // either side of it.
    every_page_is_as_wide_as_the_widest(3440.0, 1300.0, 1600.0, 788.5);
}

/// "the first-run setup keeps the 1180 px it was drawn for, in the middle of
/// a wide window": opened by the palette's command at 1850 by 1100, the
/// setup's cards 1180 across, in the middle of the window without the side
/// bar, more than 300 points from its edge.
#[test]
fn the_first_run_setup_keeps_its_1180_in_the_middle_of_a_wide_window() {
    let mut window = Opening::default().size(1850.0, 1100.0).open();
    let _ = window.answer_from_mock();
    let (left, right) = cards_across(&window);
    assert!(
        (right - left - 1587.0).abs() <= SNAPPED,
        "{left} to {right}"
    );
    command(&mut window, "Einrichtung", "Einrichtung");
    assert!(
        window
            .texts()
            .iter()
            .any(|text| text == "Das steckt in deinem Rechner"),
        "the setup's first step"
    );
    let (left, right) = cards_across(&window);
    assert!(
        (right - left - 1180.0).abs() <= SNAPPED,
        "{left} to {right}"
    );
    let main = main_of(&window);
    let margins = (
        left - main.min.x - crate::look::SPACE[7],
        main.max.x - crate::shell::GUTTER - crate::look::SPACE[7] - right,
    );
    assert!((margins.0 - margins.1).abs() <= SNAPPED, "{margins:?}");
    assert!(left > 300.0, "{left}");
    assert_eq!(sideways(&window), Vec::<String>::new());
}

// The probes' counter-checks: were they blind, every case above would pass
// whatever the pages did. Each puts the fault its probe was written for
// back from outside.

/// The probe does see a page and a window that are too wide: the info page
/// fits, and held to an edge 400 points short of `main`'s, its rows reach
/// past it.
#[test]
fn the_probe_does_see_a_page_too_wide_for_its_edge() {
    let window = Case::page("the info page", "system/info").open();
    assert_eq!(sideways(&window), Vec::<String>::new());
    let held = main_of(&window).max.x - 400.0;
    let wide = sideways_past(&window, held);
    assert!(
        wide.iter().any(|each| each.starts_with("painted")),
        "{wide:#?}"
    );
    assert!(
        wide.iter().any(|each| each.starts_with("told")),
        "{wide:#?}"
    );
}

/// "the probe does see a card whose body has no rule": the events page's
/// cards taken in by the padding their bodies keep, as if the rows began on
/// the frame, and the probe names the lines and the dot of the state card's
/// row.
#[test]
fn the_probe_does_see_a_card_whose_body_has_no_padding() {
    let window = Case::page("the events page", "events").open();
    let cards = cards(&window);
    assert_eq!(close_on(&window, &cards).close, Vec::<String>::new());
    let tight: Vec<Rect> = cards.iter().map(|card| card.shrink(10.0)).collect();
    let found = close_on(&window, &tight);
    assert!(found.close.len() >= 4, "{found:#?}");
    assert!(
        found.close.iter().any(|each| each.starts_with("a mark")),
        "{found:#?}"
    );
}

/// "the probe does see a paragraph held to a line length": the settings
/// page's paragraphs as if each had been broken 100 points narrower than it
/// was, and the probe finds nine in ten of them - the hints of the rows
/// beside their controls among them; the rest end 100 points sooner beside a
/// field of their own rows, which is then their neighbour.
#[test]
fn the_probe_does_see_a_paragraph_held_narrower() {
    let window = Case::page("the settings page", "settings").open();
    let before = narrow_text(&window);
    assert!(before.wrapped > 5, "{before:?}");
    assert_eq!(before.narrow, Vec::<String>::new());
    let held: Vec<Wrap> = window
        .wrapped()
        .iter()
        .map(|wrap| Wrap {
            width: wrap.width - 100.0,
            ..wrap.clone()
        })
        .collect();
    let found = narrow_of(&window, &held);
    assert!(found.narrow.len() * 10 >= before.wrapped * 9, "{found:#?}");
    assert!(
        found
            .narrow
            .iter()
            .any(|each| each.starts_with("\"Für Messwerte")),
        "{found:#?}"
    );
}

// The probes of single pages and subjects, one module each, built on the
// probes above.
mod accessibility;
mod axes;
mod forced;
mod graphics;
mod hysteresis;
mod legibility;
mod overview;
mod pages;
mod processor;
mod programs;
mod rows;
mod sensors;
