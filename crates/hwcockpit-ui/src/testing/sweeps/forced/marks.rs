// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The window's bars, marks and lines while Windows forces its own colours:
//! one case a place, each in "high contrast white" and "high contrast
//! black".
//!
//! **The rule every case holds is the palette's in a contrast theme and the
//! components' own**: a reading's bar or fill is `CanvasText` or the
//! series colour it had, what marks or points at something `Highlight`, what
//! is secondary to a reading `GrayText`, and a mark on a bar of its own
//! colour has a pixel of `Canvas` round it. Each case asks whether each such
//! shape stands apart from the ground it stands on - and, where it stands on
//! or beside another shape, from that one too.
//!
//! The shapes are found in the window drawn in the dark theme by the colour
//! the drawing code gives each there - a core's bar in `look::SERIES[0]`,
//! `accent` or `warn`, a stretch of the hour in its tone at 30 % -, inside
//! the card or the field they belong to, and in the contrast theme where
//! they were ([`Both::shapes`]).
//! The colours compared are the painted ones, each over the fills under it,
//! as in `forced.rs`.

use egui::accesskit::Role;
use egui::{Color32, Key, Rect};
use egui_kittest::kittest::Queryable;

use super::super::{card_of, cards, main_of};
use super::{APART, Kind, Look, SYSTEMS, alike, apart, colour_of, kind, named, over, shown};
use crate::look::{DARK, SERIES, System};
use crate::mock::address::{Address, GraphicsWord, Scenario, ServiceWord};
use crate::testing::{Drawn, Opening, Window};

/// One shape a case asks of: where it was painted in the window as
/// everybody sees it, and in the contrast theme.
#[derive(Debug, Clone, Copy)]
struct Shape {
    seen: usize,
    forced: usize,
}

/// The window of a case twice: in the dark theme, to find its shapes by
/// their colours, and in the contrast theme.
struct Both {
    before: Window,
    after: Window,
    seen: Look,
    forced: Look,
    theme: &'static str,
}

impl Both {
    /// Both windows opened as `opening` says, each made ready by `ready`.
    fn open(opening: &Opening, system: System, ready: &dyn Fn(&mut Window)) -> Self {
        let made = |opening: Opening| {
            let mut window = opening.open();
            let _ = window.answer_from_mock();
            ready(&mut window);
            let _ = window.answer_from_mock();
            window
        };
        let before = made(Opening {
            dark: true,
            contrast: None,
            ..opening.clone()
        });
        let after = made(opening.clone().forced(system));
        let (seen, forced) = (Look::of(&before), Look::of(&after));
        Self {
            before,
            after,
            seen,
            forced,
            theme: if system.dark() { "black" } else { "white" },
        }
    }

    /// The same done to both windows, and both looked at again.
    fn both(&mut self, act: impl Fn(&mut Window)) {
        act(&mut self.before);
        act(&mut self.after);
        self.seen = Look::of(&self.before);
        self.forced = Look::of(&self.after);
    }

    /// The card whose head holds the link `link` ("Seite „Prozessor“
    /// öffnen"), by the window as everybody sees it.
    fn card(&self, link: &str) -> Rect {
        self.card_named(Role::Link, link)
    }

    /// The card that holds what a screen reader is told is `role` named
    /// `name`.
    fn card_named(&self, role: Role, name: &str) -> Rect {
        let head = self.before.find(role, name).rect;
        card_of(&cards(&self.before), head).unwrap_or_else(|| panic!("the card of {name}"))
    }

    /// The shapes painted inside `region` that `pick` takes, each with its
    /// counterpart in the contrast theme: the shape of the same kind
    /// nearest to where it was. At least one, and every one with its
    /// counterpart.
    fn shapes(&self, what: &str, region: Rect, pick: impl Fn(&Drawn) -> bool) -> Vec<Shape> {
        let mut found = Vec::new();
        for (at, drawn) in self.seen.drawn.iter().enumerate() {
            if !region.expand(1.0).contains_rect(drawn.rect)
                || !shown(drawn, self.seen.screen)
                || !pick(drawn)
            {
                continue;
            }
            let forced = self
                .forced
                .drawn
                .iter()
                .enumerate()
                .filter(|(_, each)| kind(each) == kind(drawn) && alike(each, drawn.rect))
                .min_by(|(_, one), (_, other)| {
                    let off = |each: &Drawn| {
                        (each.rect.min - drawn.rect.min).length()
                            + (each.rect.max - drawn.rect.max).length()
                    };
                    off(one).total_cmp(&off(other))
                })
                .map_or_else(
                    || {
                        panic!(
                            "{what} ({}): {} has nothing where it was",
                            self.theme,
                            named(drawn)
                        )
                    },
                    |(index, _)| index,
                );
            found.push(Shape { seen: at, forced });
        }
        assert!(!found.is_empty(), "{what} ({}): none found", self.theme);
        found
    }

    fn drawn(&self, shape: Shape) -> &Drawn {
        &self.forced.drawn[shape.forced]
    }

    /// The colour a shape is painted in, over what it stands on.
    fn colour(&self, shape: Shape) -> Color32 {
        let ground = self.forced.ground(shape.forced);
        colour_of(self.drawn(shape)).map_or(ground, |colour| over(colour, ground))
    }

    /// What it stands on.
    fn ground(&self, shape: Shape) -> Color32 {
        self.forced.ground(shape.forced)
    }

    /// The edge painted round it after it - an outline -, over its ground.
    fn outline(&self, shape: Shape) -> Option<Color32> {
        let rect = self.drawn(shape).rect;
        let ground = self.ground(shape);
        self.forced.drawn[shape.forced + 1..]
            .iter()
            .find(|each| {
                kind(each) == Kind::Filled && each.edge.is_some() && alike(each, rect.expand(1.0))
            })
            .and_then(|each| each.edge)
            .map(|edge| over(edge, ground))
    }

    /// Every shape stands apart from its ground.
    fn stand_on_their_ground(&self, what: &str, shapes: &[Shape]) {
        for (at, shape) in shapes.iter().enumerate() {
            let (colour, ground) = (self.colour(*shape), self.ground(*shape));
            assert!(
                apart(colour, ground, APART),
                "{what} {} ({}), {}: {:?} on {:?}",
                at + 1,
                self.theme,
                named(self.drawn(*shape)),
                colour.to_array(),
                ground.to_array()
            );
        }
    }

    /// Every shape of `one` stands apart from every shape of `other`, or
    /// has an outline that stands apart from both (for a mark on a bar of
    /// its own colour).
    fn stand_apart_from(&self, what: &str, one: &[Shape], other: &[Shape]) {
        for shape in one {
            for beside in other {
                let (colour, next) = (self.colour(*shape), self.colour(*beside));
                if apart(colour, next, APART) {
                    continue;
                }
                let outline = self.outline(*shape);
                assert!(
                    outline
                        .is_some_and(|line| apart(line, colour, APART) && apart(line, next, APART)),
                    "{what} ({}), {}: {:?} beside {:?}, outlined in {outline:?}",
                    self.theme,
                    named(self.drawn(*shape)),
                    colour.to_array(),
                    next.to_array()
                );
            }
        }
    }

    /// `hatched_on_its_ground`: of shapes drawn as one pattern, one at least
    /// stands apart from its ground.
    fn hatched_on_its_ground(&self, what: &str, shapes: &[Shape]) {
        assert!(
            shapes
                .iter()
                .any(|shape| apart(self.colour(*shape), self.ground(*shape), APART)),
            "{what} ({}): no stroke of it apart from its ground",
            self.theme
        );
    }
}

/// The shapes of `shapes` that lie inside one of `inside`.
fn within(both: &Both, shapes: &[Shape], inside: &[Shape]) -> Vec<Shape> {
    shapes
        .iter()
        .copied()
        .filter(|shape| {
            let rect = both.seen.drawn[shape.seen].rect;
            inside.iter().any(|field| {
                both.seen.drawn[field.seen]
                    .rect
                    .expand(0.5)
                    .contains_rect(rect)
            })
        })
        .collect()
}

fn filled(drawn: &Drawn, colour: Color32) -> bool {
    kind(drawn) == Kind::Filled && drawn.fill == Some(colour)
}

/// `color-mix` of a colour with nothing: its hue at that alpha.
fn faded(colour: Color32, alpha: u8) -> Color32 {
    Color32::from_rgba_unmultiplied(colour.r(), colour.g(), colour.b(), alpha)
}

/// Gives the first hour chart inside `region` its mark with the keyboard,
/// as somebody reading it would.
fn marked(window: &mut Window, region: Rect) {
    window
        .query_all_by_role(Role::Slider)
        .find(|node| region.contains_rect(node.rect()))
        .unwrap_or_else(|| panic!("an hour chart in {region:?}"))
        .focus();
    window.step();
    window.key(Key::ArrowLeft);
}

/// The overview at 1240 points, tall enough for its rows of cards to
/// stand in the window.
fn overview(address: Address) -> Opening {
    Opening::default().address(address).size(1240.0, 1700.0)
}

fn at_page(page: &str, height: f32) -> Opening {
    Opening::default().page(page).size(1240.0, height)
}

/// The overview's lanes of the cores, each with its bar: the fields of
/// `bg_sunken` 60 points high on the processor's card, and the bars in them
/// in `look::SERIES[0]`, `accent` or `warn`.
fn cores(both: &Both) -> Vec<Shape> {
    let card = both.card("Seite „Prozessor“ öffnen");
    let lanes = both.shapes("a lane", card, |drawn| {
        filled(drawn, DARK.bg_sunken) && (drawn.rect.height() - 60.0).abs() < 1.0
    });
    let bars = both.shapes("a core", card, |drawn| {
        [SERIES[0], DARK.accent, DARK.warn]
            .iter()
            .any(|colour| filled(drawn, *colour))
    });
    within(both, &bars, &lanes)
}

#[test]
fn on_the_overview_at_the_throttling_point_every_core_s_bar_stands_apart_from_its_lane() {
    for system in SYSTEMS {
        let throttling = Address {
            scenario: Scenario::Throttling,
            ..Address::PLAIN
        };
        let both = Both::open(&overview(throttling), system, &|_| {});
        let bars = cores(&both);
        assert!(
            bars.iter()
                .any(|bar| both.seen.drawn[bar.seen].fill == Some(DARK.warn)),
            "cores past the throttling point"
        );
        both.stand_on_their_ground("a core", &bars);
    }
}

#[test]
fn on_the_overview_on_an_ordinary_day_the_warmest_core_stands_apart_from_its_lane_and_from_an_ordinary_core()
 {
    for system in SYSTEMS {
        let both = Both::open(&overview(Address::PLAIN), system, &|_| {});
        let bars = cores(&both);
        let was = |colour: Color32| -> Vec<Shape> {
            bars.iter()
                .copied()
                .filter(|bar| both.seen.drawn[bar.seen].fill == Some(colour))
                .collect()
        };
        let (warmest, ordinary) = (was(DARK.accent), was(SERIES[0]));
        assert!(
            !warmest.is_empty() && !ordinary.is_empty(),
            "a warmest core and an ordinary one"
        );
        both.stand_on_their_ground("the warmest core", &warmest);
        both.stand_apart_from("the warmest core", &warmest, &ordinary);
        both.stand_on_their_ground("an ordinary core", &ordinary);
    }
}

#[test]
fn on_the_overview_the_band_s_scale_and_ceiling_the_programs_shares_and_the_hour_s_mark_stand_apart()
 {
    use crate::pages::overview::processor::RULE_DARK;
    for system in SYSTEMS {
        let mut both = Both::open(&overview(Address::PLAIN), system, &|_| {});
        let card = both.card("Seite „Prozessor“ öffnen");
        let line = |drawn: &Drawn, colour: Color32| {
            filled(drawn, colour) && drawn.rect.height() <= 1.01 && drawn.rect.width() > 100.0
        };
        // The lines of the scale and the ceiling, over the band of cores.
        let scale = both.shapes("a line of the scale", card, |drawn| line(drawn, RULE_DARK));
        both.stand_on_their_ground("a line of the scale", &scale);
        let ceiling = both.shapes("the ceiling", card, |drawn| {
            line(drawn, faded(DARK.warn, 140))
        });
        both.stand_on_their_ground("the ceiling", &ceiling);
        for limit in &ceiling {
            // The top of a warmest core's bar reaches up to it, in its
            // colour.
            let outline = both.outline(*limit);
            assert!(
                outline.is_some_and(|edge| apart(edge, both.colour(*limit), APART)),
                "the ceiling ({}), outlined in {outline:?}",
                both.theme
            );
        }

        // The programs that hold the most memory, on the memory's card.
        let memory = both.card("Seite „Arbeitsspeicher“ öffnen");
        let shares = both.shapes("a program's share", memory, |drawn| {
            filled(drawn, DARK.ink_faint) && (drawn.rect.height() - 3.0).abs() < 0.5
        });
        both.stand_on_their_ground("a program's share", &shares);

        // The processor's hour, with its mark set by the keyboard.
        both.both(|window| marked(window, card));
        let mark = both.shapes("the hour's mark", card, |drawn| {
            filled(drawn, DARK.ink_dim) && drawn.rect.width() <= 1.01 && drawn.rect.height() > 20.0
        });
        both.stand_on_their_ground("the hour's mark", &mark);
    }
}

/// The hairlines of the hour charts inside `region`: lines of `rule` a point
/// high across an hour chart's slider.
fn hairlines(both: &Both, region: Rect) -> Vec<Shape> {
    let hours: Vec<Rect> = both
        .before
        .find_all(Role::Slider)
        .into_iter()
        .filter(|hour| region.contains_rect(hour.rect))
        .map(|hour| hour.rect)
        .collect();
    both.shapes("a hairline of an hour", region, |drawn| {
        filled(drawn, DARK.rule)
            && drawn.rect.height() <= 1.01
            && hours
                .iter()
                .any(|hour| hour.expand(1.0).contains_rect(drawn.rect))
    })
}

/// "on the overview and a card's page, the hairlines of an hour's axis
/// stand apart from the drawing", its first page.
#[test]
fn on_the_overview_the_hairlines_of_an_hour_s_axis_stand_apart_from_the_drawing() {
    for system in SYSTEMS {
        let both = Both::open(&overview(Address::PLAIN), system, &|_| {});
        let card = both.card("Seite „Prozessor“ öffnen");
        both.stand_on_their_ground(
            "a hairline of the processor's hour",
            &hairlines(&both, card),
        );
    }
}

/// The same, its second: the card's fields each draw their hour with the
/// same axis.
#[test]
fn on_a_card_s_page_the_hairlines_of_an_hour_s_axis_stand_apart_from_the_drawing() {
    for system in SYSTEMS {
        let both = Both::open(&at_page("hardware/gpu/0", 1400.0), system, &|_| {});
        let main = main_of(&both.before);
        both.stand_on_their_ground("a hairline of a field's hour", &hairlines(&both, main));
    }
}

/// The fields of the bars on a page: the rectangles of
/// `bg_sunken` in `main`; where the reading has been this hour, in its
/// tone at 30 %; and the reading now, in its tone.
fn reaches_and_fills(both: &Both) -> (Vec<Shape>, Vec<Shape>, Vec<Shape>) {
    let main = main_of(&both.before);
    let fields = both.shapes("a bar's field", main, |drawn| {
        filled(drawn, DARK.bg_sunken) && drawn.rect.height() <= 16.0 && drawn.rect.width() > 40.0
    });
    let reaches = both.shapes("a stretch of the hour", main, |drawn| {
        kind(drawn) == Kind::Filled && drawn.fill.is_some_and(|fill| fill.a() == 77)
    });
    let fills = both.shapes("a reading's fill", main, |drawn| {
        kind(drawn) == Kind::Filled
            && drawn
                .fill
                .is_some_and(|fill| fill.a() == 255 && fill != DARK.bg_sunken)
    });
    let (reaches, fills) = (
        within(both, &reaches, &fields),
        within(both, &fills, &fields),
    );
    (fields, reaches, fills)
}

/// Each stretch stands on its field and apart from the fill of its own
/// field.
fn reaches_stand_apart(both: &Both) {
    let (fields, reaches, fills) = reaches_and_fills(both);
    assert!(
        !reaches.is_empty(),
        "stretches of the hour ({})",
        both.theme
    );
    both.stand_on_their_ground("a stretch", &reaches);
    let mut paired = 0;
    for field in &fields {
        let mine = within(both, &reaches, &[*field]);
        let beside = within(both, &fills, &[*field]);
        if !mine.is_empty() && !beside.is_empty() {
            paired += 1;
            both.stand_apart_from("a stretch", &mine, &beside[..1]);
        }
    }
    assert!(
        paired > 0,
        "stretches drawn with their fills ({})",
        both.theme
    );
}

#[test]
fn on_the_processor_page_where_a_reading_has_been_stands_apart_from_its_bar_s_ground_and_from_its_fill()
 {
    for system in SYSTEMS {
        let both = Both::open(&at_page("hardware/cpu", 1400.0), system, &|_| {});
        reaches_stand_apart(&both);
    }
}

#[test]
fn on_the_processor_page_in_columns_the_lines_of_a_band_s_scale_stand_apart_from_its_ground() {
    use crate::pages::overview::processor::RULE_DARK;
    for system in SYSTEMS {
        let both = Both::open(&at_page("hardware/cpu", 1400.0), system, &|window| {
            window.press(Role::RadioButton, "Säulen");
        });
        assert_eq!(
            both.after.find(Role::RadioButton, "Säulen").toggled,
            Some(egui::accesskit::Toggled::True)
        );
        let main = main_of(&both.before);
        let lines = both.shapes("a line of a band's scale", main, |drawn| {
            filled(drawn, RULE_DARK) && drawn.rect.height() <= 1.01
        });
        both.stand_on_their_ground("a line of a band's scale", &lines);
    }
}

#[test]
fn on_the_control_page_the_duty_and_the_piece_where_a_fan_stands_still_stand_apart_from_their_track()
 {
    for system in SYSTEMS {
        let both = Both::open(&at_page("rules/outputs", 1400.0), system, &|_| {});
        let main = main_of(&both.before);
        let tracks = both.shapes("an output's track", main, |drawn| {
            filled(drawn, DARK.line) && drawn.rect.height() > 2.0 && drawn.rect.height() <= 12.0
        });
        let duties = both.shapes("an output's duty", main, |drawn| {
            kind(drawn) == Kind::Filled
                && drawn
                    .fill
                    .is_some_and(|fill| fill.a() == 255 && fill != DARK.line)
        });
        let duties = within(&both, &duties, &tracks);
        assert!(!duties.is_empty(), "the outputs' duty ({})", both.theme);
        both.stand_on_their_ground("a duty", &duties);
        // Hatched, so read by its strokes: a measured fan has the piece in
        // which it does not turn (`mock/config.rs`).
        let floors = both.shapes("the hatched floors", main, |drawn| {
            kind(drawn) == Kind::Line && drawn.ink == Some(DARK.ink_faint.gamma_multiply(0.6))
        });
        both.hatched_on_its_ground("the piece where a fan stands still", &floors);
    }
}

#[test]
fn on_the_page_of_the_graphics_in_a_processor_where_its_engines_and_its_memory_have_been_stands_apart()
 {
    for system in SYSTEMS {
        // The made-up machine with the graphics of its processor before its
        // card (`mock/graphics.rs`).
        let integrated = Address {
            graphics: GraphicsWord::Integrated,
            ..Address::PLAIN
        };
        let both = Both::open(
            &at_page("hardware/gpu/0", 1400.0).address(integrated),
            system,
            &|_| {},
        );
        assert!(both.after.try_find(Role::Heading, "Grafik 1").is_some());
        reaches_stand_apart(&both);
    }
}

/// The mark on the first hour of a field: a line of `ink_dim` a point wide
/// down the hour.
fn hour_mark(both: &mut Both, region: Rect) -> Vec<Shape> {
    both.both(|window| marked(window, region));
    both.shapes("the hour's mark", region, |drawn| {
        filled(drawn, DARK.ink_dim) && drawn.rect.width() <= 1.01 && drawn.rect.height() > 20.0
    })
}

#[test]
fn on_the_page_of_a_card_the_mark_on_a_field_s_hour_stands_apart_from_the_drawing() {
    for system in SYSTEMS {
        let mut both = Both::open(&at_page("hardware/gpu/0", 1400.0), system, &|_| {});
        let main = main_of(&both.before);
        let mark = hour_mark(&mut both, main);
        both.stand_on_their_ground("the hour's mark", &mark);
    }
}

#[test]
fn on_the_drives_page_the_drive_s_thresholds_the_read_half_and_what_is_used_up_stand_apart() {
    for system in SYSTEMS {
        let both = Both::open(&at_page("hardware/drives", 2400.0), system, &|_| {});
        let main = main_of(&both.before);

        // A threshold the drive named, on the spare's and the temperature's
        // bars; on the temperature's it may stand on a fill of its own
        // colour.
        let limits = both.shapes("a threshold", main, |drawn| {
            filled(drawn, DARK.warn) && (drawn.rect.width() - 2.0).abs() < 0.5
        });
        both.stand_on_their_ground("a threshold", &limits);
        let bars = both.shapes("a bar's fill", main, |drawn| {
            kind(drawn) == Kind::Filled
                && (drawn.rect.height() - 8.0).abs() < 0.5
                && drawn.fill.is_some_and(|fill| {
                    fill.a() == 255 && ![DARK.warn, DARK.line, DARK.bg_sunken].contains(&fill)
                })
        });
        let mut paired = 0;
        for limit in &limits {
            let x = both.seen.drawn[limit.seen].rect.center();
            let under: Vec<Shape> = bars
                .iter()
                .copied()
                .filter(|bar| both.seen.drawn[bar.seen].rect.contains(x))
                .collect();
            if !under.is_empty() {
                paired += 1;
                both.stand_apart_from("a threshold", &[*limit], &under);
            }
        }
        assert!(paired > 0, "thresholds on a fill ({})", both.theme);

        // The read half of what was moved, on the bar and in its key.
        let read = faded(SERIES[1], 115);
        let pair = both.shapes("the bar of what was moved", main, |drawn| {
            filled(drawn, read) && drawn.rect.height() > 7.5
        });
        both.stand_on_their_ground("the read half", &pair);
        // The written half stands in it, so the read half is its ground
        // here.
        let written = both.shapes("the written half", main, |drawn| {
            filled(drawn, SERIES[0]) && drawn.rect.height() > 7.5
        });
        let written = within(&both, &written, &pair);
        both.stand_on_their_ground("the written half", &written);
        let key = |colour: Color32| {
            move |drawn: &Drawn| {
                filled(drawn, colour)
                    && (drawn.rect.width() - 8.0).abs() < 0.5
                    && (drawn.rect.height() - 8.0).abs() < 0.5
            }
        };
        let read_key = both.shapes("the key of the read half", main, key(read));
        both.stand_on_their_ground("the key of the read half", &read_key);
        let written_key = both.shapes("the key of the written half", main, key(SERIES[0]));
        both.stand_apart_from("the key of the read half", &read_key, &written_key);

        // What is used up of the drive's life, and the ten divisions over
        // it.
        let lifebars = both.shapes("the bar of what is used up", main, |drawn| {
            filled(drawn, DARK.bg_sunken)
                && (drawn.rect.height() - 20.0).abs() < 0.5
                && drawn.rect.width() > 200.0
        });
        let used = both.shapes("what is used up", main, |drawn| {
            kind(drawn) == Kind::Line && drawn.ink.is_some_and(|ink| ink == SERIES[0])
        });
        let used = within(&both, &used, &lifebars);
        assert!(!used.is_empty(), "what is used up ({})", both.theme);
        both.stand_on_their_ground("what is used up", &used);
        let ticks = both.shapes("the divisions of that bar", main, |drawn| {
            filled(drawn, DARK.line_soft) && drawn.rect.width() <= 1.01
        });
        both.hatched_on_its_ground("the divisions", &within(&both, &ticks, &lifebars));
    }
}

#[test]
fn on_the_memory_page_the_size_of_the_memory_across_the_promise_s_bar_and_in_the_hour_s_legend_stands_apart()
 {
    for system in SYSTEMS {
        let both = Both::open(&at_page("hardware/memory", 1400.0), system, &|_| {});
        let main = main_of(&both.before);
        let edges = both.shapes("the size of the memory", main, |drawn| {
            filled(drawn, DARK.ink_dim)
                && drawn.rect.width() <= 1.01
                && (drawn.rect.height() - 10.0).abs() < 0.5
        });
        both.stand_on_their_ground("the size of the memory", &edges);
        let pieces = both.shapes("the promise's piece", main, |drawn| {
            filled(drawn, SERIES[1]) && (drawn.rect.height() - 10.0).abs() < 0.5
        });
        both.stand_apart_from("the size of the memory", &edges, &pieces);

        // The same size in the hour's legend: a dash.
        let swatch = both.shapes("the swatch of the memory's size", main, |drawn| {
            filled(drawn, DARK.ink_faint)
                && (drawn.rect.height() - 3.0).abs() < 0.5
                && drawn.rect.width() <= 12.0
        });
        both.hatched_on_its_ground("the swatch of the memory's size", &swatch);
    }
}

/// A ring of parts and the swatches that name them, inside
/// `region`: the arcs, a run of lines painted one after the other whose
/// boxes together are as tall as they are wide, and the swatches of 6 to
/// 12 points beside them, each in the parts' order. Says how many arcs the
/// ring has.
fn ring_agrees_with_its_legend(both: &Both, what: &str, region: Rect) -> usize {
    // The run of arcs, in the window as everybody sees it.
    let drawn = &both.seen.drawn;
    let mut runs: Vec<Vec<usize>> = Vec::new();
    let mut run: Vec<usize> = Vec::new();
    for (at, each) in drawn.iter().enumerate() {
        if kind(each) == Kind::Line && region.contains_rect(each.rect) && each.line > 0.0 {
            run.push(at);
            continue;
        }
        if run.len() >= 2 {
            runs.push(std::mem::take(&mut run));
        }
        run.clear();
    }
    let round = runs
        .into_iter()
        .find(|run| {
            let boxed = run
                .iter()
                .fold(Rect::NOTHING, |boxed, at| boxed.union(drawn[*at].rect));
            boxed.width() >= 40.0 && (boxed.width() - boxed.height()).abs() < 4.0
        })
        .unwrap_or_else(|| panic!("{what} ({}): a ring", both.theme));
    let ring = round
        .iter()
        .fold(Rect::NOTHING, |boxed, at| boxed.union(drawn[*at].rect));
    let arcs = both.shapes(&format!("{what}, its arcs"), region, |each| {
        round
            .iter()
            .any(|at| std::ptr::eq(&raw const drawn[*at], each))
    });
    // The legend beside the ring, or under it where the card is narrow.
    let legend = Rect::from_min_max(
        egui::pos2(ring.min.x, ring.min.y - 8.0),
        egui::pos2(region.max.x, ring.max.y + 120.0),
    );
    let swatches = both.shapes(&format!("{what}, its swatches"), legend, |each| {
        kind(each) == Kind::Filled
            && !each.round
            && each.fill.is_some_and(|fill| fill.a() > 0)
            && (6.0..=12.0).contains(&each.rect.width())
            && (each.rect.width() - each.rect.height()).abs() < 0.5
            && !ring.contains_rect(each.rect)
    });
    assert_eq!(
        swatches.len(),
        arcs.len(),
        "{what} ({}): a swatch for every arc",
        both.theme
    );
    for (at, (arc, swatch)) in arcs.iter().zip(&swatches).enumerate() {
        let stroke = both.colour(*arc);
        assert!(
            apart(stroke, both.ground(*arc), APART),
            "{what} ({}), arc {}: {:?} on {:?}",
            both.theme,
            at + 1,
            stroke.to_array(),
            both.ground(*arc).to_array()
        );
        // A hollow swatch is drawn by the hairline round it.
        let hollow = !apart(both.colour(*swatch), both.ground(*swatch), APART);
        let shown = if hollow {
            both.outline(*swatch)
                .unwrap_or_else(|| both.colour(*swatch))
        } else {
            both.colour(*swatch)
        };
        assert!(
            apart(shown, both.ground(*swatch), APART),
            "{what} ({}), swatch {}: {:?} on {:?}",
            both.theme,
            at + 1,
            shown.to_array(),
            both.ground(*swatch).to_array()
        );
        assert!(
            !apart(shown, stroke, APART),
            "{what} ({}), swatch {} {:?}, its arc {:?}",
            both.theme,
            at + 1,
            shown.to_array(),
            stroke.to_array()
        );
        let next = arcs[(at + 1) % arcs.len()];
        if next.forced == arc.forced {
            continue;
        }
        let (one, other) = (both.drawn(*arc).line, both.drawn(next).line);
        assert!(
            apart(stroke, both.colour(next), APART) || one.max(other) >= 2.0 * one.min(other),
            "{what} ({}), arcs {} and {}: {:?} {one} wide, {:?} {other} wide",
            both.theme,
            at + 1,
            (at + 1) % arcs.len() + 1,
            stroke.to_array(),
            both.colour(next).to_array()
        );
    }
    arcs.len()
}

#[test]
fn on_the_memory_page_each_arc_of_the_ring_is_the_colour_of_its_swatch_and_both_stand_apart() {
    for system in SYSTEMS {
        let both = Both::open(&at_page("hardware/memory", 1400.0), system, &|_| {});
        let main = main_of(&both.before);
        // The made-up service reports a standby list, so the ring has all
        // three parts (ADR-0158).
        assert_eq!(
            ring_agrees_with_its_legend(&both, "the memory page's ring", main),
            3,
            "in use, standby and free"
        );
    }
}

#[test]
fn on_the_memory_page_of_a_service_without_a_standby_list_the_two_arcs_agree_with_their_swatches() {
    for system in SYSTEMS {
        // A service from before ADR-0158 (`--mock-service=older`): in use
        // and available, the second a hairline as what is free is.
        let older = Address {
            service: ServiceWord::Older,
            ..Address::PLAIN
        };
        let both = Both::open(
            &at_page("hardware/memory", 1400.0).address(older),
            system,
            &|_| {},
        );
        let main = main_of(&both.before);
        assert_eq!(
            ring_agrees_with_its_legend(&both, "the older service's ring", main),
            2,
            "in use and available"
        );
    }
}

#[test]
fn on_the_overview_each_arc_of_the_memory_s_ring_is_the_colour_of_its_swatch_and_both_stand_apart()
{
    for system in SYSTEMS {
        let both = Both::open(&overview(Address::PLAIN), system, &|_| {});
        let memory = both.card("Seite „Arbeitsspeicher“ öffnen");
        assert_eq!(
            ring_agrees_with_its_legend(&both, "the memory card's ring", memory),
            3,
            "in use, standby and free"
        );
    }
}

/// The dot on an hour's line with the mark set: a circle of 3.5
/// points in the line's colour, on a circle of the panel's 1.5 points
/// larger; it stands apart from the drawing, and the ring round it from the
/// dot.
fn dot_stands_on_its_line(both: &Both, what: &str, region: Rect) {
    let dots = both.shapes(what, region, |drawn| {
        kind(drawn) == Kind::Filled
            && (drawn.rect.width() - 7.0).abs() < 0.6
            && drawn.fill.is_some_and(|fill| fill != DARK.bg_panel)
            && drawn.edge.is_none()
            && drawn.ink.is_none()
    });
    both.stand_on_their_ground(what, &dots);
    for dot in &dots {
        let ring = both.ground(*dot);
        assert!(
            apart(ring, both.colour(*dot), APART),
            "{what} ({}): {:?}, ringed in {:?}",
            both.theme,
            both.colour(*dot).to_array(),
            ring.to_array()
        );
    }
}

/// "on the overview and a card's page, the dot on an hour's line stands
/// apart as a dot", its first page.
#[test]
fn on_the_overview_the_dot_on_an_hour_s_line_stands_apart_as_a_dot() {
    for system in SYSTEMS {
        let mut both = Both::open(&overview(Address::PLAIN), system, &|_| {});
        let card = both.card("Seite „Prozessor“ öffnen");
        both.both(|window| marked(window, card));
        dot_stands_on_its_line(&both, "the dot on the processor's hour", card);
    }
}

/// The same, its second: a field's hour on the card's page.
#[test]
fn on_a_card_s_page_the_dot_on_an_hour_s_line_stands_apart_as_a_dot() {
    for system in SYSTEMS {
        let mut both = Both::open(&at_page("hardware/gpu/0", 1400.0), system, &|_| {});
        let main = main_of(&both.before);
        let hour = both
            .before
            .find_all(Role::Slider)
            .into_iter()
            .find(|hour| main.contains_rect(hour.rect))
            .unwrap_or_else(|| panic!("a field's hour"))
            .rect;
        both.both(|window| marked(window, hour.expand(1.0)));
        dot_stands_on_its_line(&both, "the dot on a field's hour", hour.expand(8.0));
    }
}

/// Every drive's ring on a page, each in the box of the section its link
/// heads, agreeing with its legend; how many arcs each has, in the
/// sections' order.
fn drives_rings_agree(both: &Both, what: &str, role: Role, names: &[&str]) -> Vec<usize> {
    names
        .iter()
        .map(|name| {
            let card = both.card_named(role, name);
            ring_agrees_with_its_legend(both, &format!("{what}, the ring of {name}"), card)
        })
        .collect()
}

#[test]
fn on_the_overview_each_arc_of_a_drive_s_ring_is_the_colour_of_its_swatch_and_both_stand_apart() {
    for system in SYSTEMS {
        let both = Both::open(&overview(Address::PLAIN), system, &|_| {});
        // The made-up service's first drive has two letters, what is free
        // and what has no letter; its second one letter, what is free and
        // the rest; its third no letter and no ring.
        let arcs = drives_rings_agree(
            &both,
            "the overview",
            Role::Link,
            &[
                "Seite „Samsung SSD 970 EVO Plus 500GB“ öffnen",
                "Seite „WDC WD30EFRX-68EUZN0“ öffnen",
            ],
        );
        // Four parts and three: the part with no letter is too small to draw
        // an arc of any length on either drive, so three and two are painted
        // (`ring_chart::paint`).
        assert_eq!(arcs, [3, 2], "the arcs of each drive card's ring");
    }
}

#[test]
fn on_the_drives_page_each_arc_of_a_drive_s_ring_is_the_colour_of_its_swatch_and_both_stand_apart()
{
    for system in SYSTEMS {
        let both = Both::open(&at_page("hardware/drives", 3000.0), system, &|_| {});
        let arcs = drives_rings_agree(
            &both,
            "the drives page",
            // Each drive's name, its card's `h2`.
            Role::Heading,
            &["Samsung SSD 970 EVO Plus 500GB", "WDC WD30EFRX-68EUZN0"],
        );
        assert_eq!(arcs, [3, 2], "the arcs of each drive's ring");
    }
}

/// "tells the fields apart without their colours, while Windows forces its
/// own": in a contrast theme the palette's four steps are two system colours
/// (`look::SERIES[0]` to `look::SERIES[3]`, `CanvasText`, `Highlight`,
/// `CanvasText`, `Highlight`, held by `look.rs`), so the fields of the
/// graphics in a processor - "Auslastung", "Leistung", "Takt", "Geteilter
/// Speicher" - draw their hours in `CanvasText`, `CanvasText`, `Highlight`
/// and `Highlight`, each hour still drawn; what tells them apart is each
/// one's name and each one's dash on the chart, the third, the first, the
/// second and the fourth (`charts_of`), four dashes that differ.
#[test]
fn on_the_page_of_the_graphics_in_a_processor_the_fields_are_told_apart_without_their_colours() {
    const FIELDS: [&str; 4] = ["Auslastung", "Leistung", "Takt", "Geteilter Speicher"];
    for system in SYSTEMS {
        let integrated = Address {
            graphics: GraphicsWord::Integrated,
            ..Address::PLAIN
        };
        let mut window = at_page("hardware/gpu/0", 1400.0)
            .address(integrated)
            .forced(system)
            .open();
        let _ = window.answer_from_mock();
        let main = main_of(&window);
        let drawn = window.drawn();
        let fields: Vec<(String, Rect)> = window
            .find_all(Role::Slider)
            .into_iter()
            .filter(|hour| main.contains_rect(hour.rect))
            .filter_map(|hour| {
                let (named, _) = hour.description.as_deref()?.split_once(" im Verlauf")?;
                Some((named.to_owned(), hour.rect))
            })
            .collect();
        let names: Vec<&str> = fields.iter().map(|(name, _)| name.as_str()).collect();
        assert_eq!(names, FIELDS);
        let tones = [
            system.canvas_text,
            system.canvas_text,
            system.highlight,
            system.highlight,
        ];
        for ((name, hour), tone) in fields.iter().zip(tones) {
            // Every hour still drawn, in a colour the forced palette keeps.
            let inks: Vec<Color32> = drawn
                .iter()
                .filter(|each| {
                    kind(each) == Kind::Line && hour.expand(3.0).contains_rect(each.rect)
                })
                .filter_map(|each| each.ink)
                .collect();
            assert!(inks.contains(&tone), "{name}: {inks:?}");
        }

        // The chart's line: four readings, four dashes.
        let info = window
            .model
            .info
            .as_ref()
            .unwrap_or_else(|| panic!("the machine"));
        let words = &*window.state.speech;
        let band = crate::pages::graphics::unit::band_of(info.graphics.first(), words);
        let charts = crate::pages::graphics::unit::charts_of(&band, words);
        let slots: Vec<usize> = FIELDS
            .iter()
            .map(|name| {
                charts
                    .iter()
                    .find(|chart| chart.label == *name)
                    .unwrap_or_else(|| panic!("the chart's {name}"))
                    .slot
            })
            .collect();
        assert_eq!(slots, [3, 1, 2, 4], "series dashes 3, 1, 2, 4");
        let dashes: Vec<&[f32]> = slots
            .iter()
            .map(|slot| crate::look::SERIES_DASH[slot - 1])
            .collect();
        for (at, dash) in dashes.iter().enumerate() {
            assert!(
                dashes[at + 1..].iter().all(|other| other != dash),
                "four dashes that differ: {dashes:?}"
            );
        }
    }
}
