// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The head of every card of the overview.
//!
//! The name - a link to the card's page where it has one -, the badges
//! beside it, and at the far end the quiet remark and what the card offers.
//! The remark is either a name the hardware gives itself, cut short with its
//! whole behind it (`Tips::show_full`), or a remark about the card's numbers
//! with a sentence behind it (`why`).
//!
//! **Laid out in rows**: one row while the name, its badges,
//! the remark and the actions fit beside one another with 14 px
//! between, the remark at the far end; otherwise the
//! remark and the actions on a second row under the name, 4 px below
//! it, where the remark is cut to what the row leaves. Each row is aligned on
//! its baselines. The badges themselves go on in
//! further lines under the name where the card is too narrow for them beside
//! it, 2 px apart.
//!
//! The badges and the actions are the card's own: the card says how wide each
//! is and where its baseline lies ([`Inline`]), and draws it where [`show`]
//! says it stands.
//!
//! **A glyph before the name** (asked for on 2026-11-21), where the card
//! names one: the side bar's glyph of the page of the device the card is
//! about (`Page::glyph`), or the sensors page's glyph of the kind of reading
//! it shows (`pages/sensors/glyphs.rs`). It is drawn as the hour's charts
//! draw theirs ([`glyph`]): [`GLYPH`] on a side in `ink_dim`, its middle on
//! the middle of the name's line, [`GLYPH_GAP`] before the name; it moves the
//! badges on by its room, and a remark that no longer fits beside them goes
//! to the row under the name as any remark does. Decorative: nothing of it is
//! told to a screen reader, the name's node - its heading, its link - keeps
//! to the name's own box, and it gives way where the name would not fit
//! beside it, rather than push the name past the card's edge.

#![expect(
    clippy::indexing_slicing,
    reason = "indexes from before the lint; replaced by `get` and iterators when this file is next worked on"
)]
use egui::{CornerRadius, CursorIcon, Id, Painter, Pos2, Rect, Sense, Ui, pos2, vec2};

use crate::components::clipped::Clipped;
use crate::components::hint;
use crate::look::{self, Palette, size};
use crate::shell::State;
use crate::shell::access::Told;
use crate::shell::focus::{Landing, Ring};
use crate::shell::icons::{self, Icon};
use crate::shell::route::Page;
use crate::shell::snapped;
use crate::shell::text::{Face, Text, line_height, wrapped};

/// How large the glyph before a card's name is drawn: as large as the hour's
/// charts draw theirs (12 px).
pub(crate) const GLYPH: f32 = size::TEXT;

/// The gap between that glyph and the name after it (8 px).
pub(crate) const GLYPH_GAP: f32 = look::SPACE[3];

/// Paints the glyph before a card's name from `left`, its middle on
/// `middle` - the middle of the name's line -, [`GLYPH`] on a side in
/// `ink_dim`; says where the name after it begins, [`GLYPH_GAP`] past it.
/// Paints, and tells a screen reader nothing (`icons::paint`).
pub(crate) fn glyph(ui: &Ui, icon: Icon, left: f32, middle: f32, palette: &Palette) -> f32 {
    icons::paint(
        ui,
        icon,
        Rect::from_min_size(pos2(left, middle - GLYPH / 2.0), vec2(GLYPH, GLYPH)),
        palette.ink_dim,
    );
    left + GLYPH + GLYPH_GAP
}

/// The head's padding above and below.
const PAD_Y: f32 = 9.0;

/// And beside it, 14 px.
const PAD_X: f32 = look::SPACE[6];

/// The gap between the name's side and the remark's.
const TOP_GAP: f32 = look::SPACE[6];

/// The gap between the rows the head wraps into (4 px).
const TOP_ROW_GAP: f32 = look::SPACE[1];

/// The gap between the name and its badges (10 px), and
/// between the lines they wrap into (2 px).
const WHO_GAP: f32 = look::SPACE[4];
const WHO_ROW_GAP: f32 = look::SPACE[0];

/// The gap between the remark and the actions (10 px).
const END_GAP: f32 = look::SPACE[4];

/// The gap between the first row and a second row under it (3 px).
const UNDER_GAP: f32 = 3.0;

/// A box in a row aligned on baselines: how wide it is, and how far it
/// reaches over and under its baseline.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Inline {
    pub(crate) width: f32,
    pub(crate) above: f32,
    pub(crate) below: f32,
}

impl Inline {
    /// A box of this width and height whose baseline lies `baseline` under
    /// its top.
    pub(crate) fn of(width: f32, height: f32, baseline: f32) -> Self {
        Self {
            width,
            above: baseline,
            below: height - baseline,
        }
    }
}

/// What a card's head says.
#[derive(Debug, Clone, Default)]
pub(crate) struct Head<'a> {
    /// The name.
    pub(crate) name: &'a str,
    /// The glyph before the name, where the card has one ([`glyph`]).
    pub(crate) glyph: Option<Icon>,
    /// The page the name leads to, where there is one.
    pub(crate) page: Option<Page>,
    /// The quiet remark at the far end.
    pub(crate) aside: Option<&'a str>,
    /// The sentence behind the remark, where it has one.
    pub(crate) why: Option<&'a str>,
    /// The badges beside the name.
    pub(crate) badges: Vec<Inline>,
    /// What the card offers, after the remark.
    pub(crate) actions: Vec<Inline>,
    /// Whether the remark is an identifier, set in the mono face as every
    /// identifier of the window is (on a graphics unit's card).
    pub(crate) mono: bool,
    /// A second row under the first, as quiet as the remark, with the
    /// sentence behind it - the one thing a page may add to the head
    /// (3 px under the first: how old a drive's numbers are, on the drives'
    /// page).
    pub(crate) under: Option<&'a str>,
    pub(crate) under_why: Option<&'a str>,
    /// The second row's type where it is not `size::SMALL`: the network
    /// page's adapter at `size::NOTE`.
    pub(crate) under_size: Option<f32>,
    /// The name as a heading of this level, where the page's card is a
    /// region named by it.
    pub(crate) heading: Option<usize>,
}

impl Head<'_> {
    /// The second row's type and line.
    fn under_type(&self) -> (f32, f32) {
        let size = self.under_size.unwrap_or(size::SMALL);
        (size, line_height(size))
    }

    /// The second row broken into lines `inner` wide (`overflow-wrap:
    /// anywhere`): one line where a sentence stands behind it, which is the
    /// one thing its tip is drawn on.
    fn under_lines(&self, painter: &Painter, inner: f32, palette: &Palette) -> Vec<Text> {
        let Some(under) = self.under else {
            return Vec::new();
        };
        let (size, _) = self.under_type();
        if self.under_why.is_some() {
            vec![Text::new(
                painter,
                under,
                Face::Body,
                size,
                0.0,
                palette.ink_faint,
            )]
        } else {
            wrapped(
                painter,
                under,
                Face::Body,
                size,
                palette.ink_faint,
                inner,
                0.0,
            )
        }
    }
}

/// Where the head put the card's own boxes: the top left of each.
#[derive(Debug, Clone, Default)]
pub(crate) struct Placed {
    /// The head's height, its border included.
    pub(crate) height: f32,
    pub(crate) badges: Vec<Pos2>,
    pub(crate) actions: Vec<Pos2>,
}

/// The head laid out at a width, before anything is drawn.
struct Laid {
    /// The glyph before the name, where the head has room for it.
    glyph: Option<Icon>,
    name: Text,
    name_line: f32,
    aside: Option<Clipped>,
    aside_line: f32,
    /// The rows' heights and baselines, from the head's content top: the
    /// lines of the name and its badges, then the remark's row where it
    /// stands under them.
    rows: Vec<(f32, f32)>,
    /// How many of the rows are the name's and its badges' lines, and on
    /// which of them and how far along each of those stands, the name first.
    who_lines: usize,
    who_places: Vec<(usize, f32)>,
    /// Whether the remark and the actions stand on a row of their own.
    wrapped: bool,
    /// Where the remark's side begins, on its row.
    end_x: f32,
    height: f32,
}

#[expect(clippy::too_many_lines, reason = "the head's two rows, laid out")]
fn lay(painter: &Painter, width: f32, head: &Head<'_>, palette: &Palette) -> Laid {
    let inner = width - 2.0 * PAD_X;
    let name_line = line_height(size::HEAD);
    let name = Text::new(
        painter,
        head.name,
        Face::Semibold,
        size::HEAD,
        0.0,
        // A link where it leads to a page: `LinkText` in a contrast theme.
        if head.page.is_some() {
            palette.link(palette.ink)
        } else {
            palette.ink
        },
    );
    // The glyph before the name is the name's: it stands on the name's line,
    // inside its height, and moves the badges on by its room. It gives way
    // where the name would not fit beside it in the head: it is decorative,
    // and a name pushed past the card's edge is not.
    let glyph = head
        .glyph
        .filter(|_| GLYPH + GLYPH_GAP + name.width() <= inner + 0.01);
    let glyph_room = glyph.map_or(0.0, |_| GLYPH + GLYPH_GAP);
    let name_box = Inline::of(
        glyph_room + name.width(),
        name_line,
        name.baseline_in(name_line),
    );
    let aside_line = line_height(size::SMALL);
    let actions_width: f32 = head
        .actions
        .iter()
        .map(|action| action.width + END_GAP)
        .sum();
    let aside_face = if head.mono { Face::Mono } else { Face::Body };
    let whole_aside = head.aside.map(|aside| {
        Clipped::new(
            painter,
            aside,
            aside_face,
            size::SMALL,
            0.0,
            palette.ink_faint,
            f32::INFINITY,
        )
    });
    let who_width = name_box.width
        + head
            .badges
            .iter()
            .map(|badge| badge.width + WHO_GAP)
            .sum::<f32>();
    let aside_width = whole_aside.as_ref().map_or(0.0, Clipped::width);
    let end_width = if head.aside.is_some() {
        aside_width + actions_width
    } else {
        (actions_width - END_GAP).max(0.0)
    };
    let has_end = head.aside.is_some() || !head.actions.is_empty();
    let wrapped = has_end && who_width + TOP_GAP + end_width > inner + 0.01;
    // The remark takes what the row leaves it; cut where that is less than
    // it needs, and only where it has no sentence.
    let room = if wrapped {
        inner - actions_width
    } else {
        inner - who_width - TOP_GAP - actions_width
    };
    let aside = head.aside.map(|aside| {
        let room = if head.why.is_some() {
            f32::INFINITY
        } else {
            room.max(0.0)
        };
        Clipped::new(
            painter,
            aside,
            aside_face,
            size::SMALL,
            0.0,
            palette.ink_faint,
            room,
        )
    });
    let aside_box = aside.as_ref().map(|aside| {
        Inline::of(
            aside.width(),
            aside_line,
            aside.text.baseline_in(aside_line),
        )
    });
    let row = |items: &[Inline]| {
        let above = items.iter().map(|item| item.above).fold(0.0, f32::max);
        let below = items.iter().map(|item| item.below).fold(0.0, f32::max);
        (above + below, above)
    };
    let mut who: Vec<Inline> = vec![name_box];
    who.extend(head.badges.iter().copied());
    let mut end: Vec<Inline> = aside_box.into_iter().collect();
    end.extend(head.actions.iter().copied());
    // The name and its badges, in as many lines as the width needs.
    let who_places = flowed(&who, inner);
    let who_lines = who_places.last().map_or(1, |(line, _)| line + 1);
    let who_rows: Vec<(f32, f32)> = (0..who_lines)
        .map(|line| {
            let items: Vec<Inline> = who
                .iter()
                .zip(&who_places)
                .filter(|(_, (at, _))| *at == line)
                .map(|(item, _)| *item)
                .collect();
            row(&items)
        })
        .collect();
    let wrapped = wrapped || (has_end && who_lines > 1);
    let rows = if !has_end || who_lines > 1 {
        let mut rows = who_rows;
        if has_end {
            rows.push(row(&end));
        }
        rows
    } else if wrapped {
        vec![row(&who), row(&end)]
    } else {
        let mut all = who.clone();
        all.extend(end.iter().copied());
        vec![row(&all)]
    };
    let end_drawn = aside.as_ref().map_or(0.0, Clipped::width)
        + if head.aside.is_some() {
            actions_width
        } else {
            (actions_width - END_GAP).max(0.0)
        };
    let end_x = if wrapped { 0.0 } else { inner - end_drawn };
    let tops = row_tops(&rows, who_lines);
    let content =
        tops.last().copied().unwrap_or(0.0) + rows.last().map_or(0.0, |(height, _)| *height);
    #[expect(clippy::cast_precision_loss, reason = "a line or two")]
    let under = if head.under.is_some() {
        UNDER_GAP
            + head.under_type().1 * head.under_lines(painter, inner, palette).len().max(1) as f32
    } else {
        0.0
    };
    let height = 2.0 * PAD_Y + content + under + 1.0;
    Laid {
        glyph,
        name,
        name_line,
        aside,
        aside_line,
        rows,
        who_lines,
        who_places,
        wrapped,
        end_x,
        height,
    }
}

/// Where the name and its badges stand at `inner`: each one's line and how
/// far along it, `WHO_GAP` apart, a line begun where one would run past the
/// end.
fn flowed(items: &[Inline], inner: f32) -> Vec<(usize, f32)> {
    let mut line = 0;
    let mut x = 0.0;
    items
        .iter()
        .map(|item| {
            if x > 0.0 && x + item.width > inner + 0.01 {
                line += 1;
                x = 0.0;
            }
            let at = (line, x);
            x += item.width + WHO_GAP;
            at
        })
        .collect()
}

/// The rows' tops from the head's content top: the name's lines
/// `WHO_ROW_GAP` apart, the remark's row `TOP_ROW_GAP` under them.
fn row_tops(rows: &[(f32, f32)], who_lines: usize) -> Vec<f32> {
    let mut top = 0.0;
    rows.iter()
        .enumerate()
        .map(|(index, (height, _))| {
            let at = top;
            let gap = if index + 1 < who_lines {
                WHO_ROW_GAP
            } else {
                TOP_ROW_GAP
            };
            top += height + gap;
            at
        })
        .collect()
}

/// How tall the head comes out at `width` - the card's width inside its
/// frame - its border included.
pub(crate) fn height(painter: &Painter, width: f32, head: &Head<'_>, palette: &Palette) -> f32 {
    lay(painter, width, head, palette).height
}

/// Draws the head at the top of `rect` - the card inside its frame - and
/// says where it put the badges and the actions, for the card to draw them
/// there. `id` makes the head's controls the card's own.
#[expect(
    clippy::too_many_lines,
    reason = "the band, the name, the badges, the remark, the actions and the second row in the order they stand"
)]
pub(crate) fn show(
    ui: &Ui,
    id: Id,
    rect: Rect,
    head: &Head<'_>,
    palette: &Palette,
    state: &mut State,
) -> Placed {
    let painter = ui.painter();
    let laid = lay(painter, rect.width(), head, palette);
    let band = Rect::from_min_size(rect.min, vec2(rect.width(), laid.height));
    // Inside the card's frame, whose corner clips it: rounded at the top by
    // the frame's corner less its edge.
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "the window's corner is a few points"
    )]
    let inner_corner = (look::RADIUS - 1.0).max(0.0) as u8;
    painter.rect_filled(
        snapped(ui, band),
        CornerRadius {
            nw: inner_corner,
            ne: inner_corner,
            sw: 0,
            se: 0,
        },
        palette.bg_sunken,
    );
    let rule = Rect::from_min_size(pos2(band.min.x, band.max.y - 1.0), vec2(band.width(), 1.0));
    painter.rect_filled(snapped(ui, rule), CornerRadius::ZERO, palette.line_soft);

    let left = rect.min.x + PAD_X;
    let top = rect.min.y + PAD_Y;
    let (_, first_baseline) = laid.rows[0];
    let baseline = top + first_baseline;

    // The glyph before the name, on the middle of its line; the name, a link
    // where it leads to a page, its node on its own words alone.
    let name_top = baseline - laid.name.baseline_in(laid.name_line);
    let name_x = laid.glyph.map_or(left, |icon| {
        glyph(ui, icon, left, name_top + laid.name_line / 2.0, palette)
    });
    let name_rect = Rect::from_min_size(
        pos2(name_x, name_top),
        vec2(laid.name.width(), laid.name_line),
    );
    laid.name.paint_on_baseline(painter, name_x, baseline);
    if let Some(level) = head.heading {
        Told::heading(head.name, level).at(ui, id.with("heading"), name_rect);
    }
    if let Some(page) = head.page {
        let response = ui
            .interact(name_rect, id.with("name"), Sense::click())
            .on_hover_cursor(CursorIcon::PointingHand);
        let focused = state
            .focus
            .stop(ui, &response, Ring::around(name_rect, 0.0));
        // A link to the page, named "Prozessor öffnen".
        Told::link(&state.speech.open_page(laid.name.text())).on(ui, &response);

        if response.hovered() || state.focus.visible(focused) {
            let underline = Rect::from_min_size(
                pos2(name_x, baseline.round() + 1.0),
                vec2(laid.name.width(), 1.0),
            );
            painter.rect_filled(
                snapped(ui, underline),
                CornerRadius::ZERO,
                palette.link(palette.ink),
            );
        }
        // A press with the main button or Enter opens the page, with a key
        // held as well; the middle button opens nothing (`follow`, `refuse`).
        if crate::shell::focus::activated(ui, &response, true) && state.go(page) {
            state.focus.land(ui, Landing::Title);
        }
    }
    let tops = row_tops(&laid.rows, laid.who_lines);
    let mut placed = Placed {
        height: laid.height,
        ..Placed::default()
    };
    for (badge, (line, along)) in head.badges.iter().zip(laid.who_places.iter().skip(1)) {
        let line_baseline = top + tops[*line] + laid.rows[*line].1;
        placed
            .badges
            .push(pos2(left + along, line_baseline - badge.above));
    }

    // The remark and the actions, at the far end or on the row under.
    let (end_baseline, mut x) = if laid.wrapped {
        let at = laid.rows.len() - 1;
        (top + tops[at] + laid.rows[at].1, left)
    } else {
        (baseline, left + laid.end_x)
    };
    if let Some(aside) = &laid.aside {
        match head.why {
            None => {
                aside.show(
                    ui,
                    id.with("aside"),
                    x,
                    end_baseline,
                    laid.aside_line,
                    palette,
                    state,
                );
            }
            Some(why) => {
                hint::show(
                    ui,
                    id.with("aside"),
                    &aside.text,
                    x,
                    end_baseline,
                    laid.aside_line,
                    Some(why),
                    palette,
                    state,
                );
            }
        }
        x += aside.width() + END_GAP;
    }
    for action in &head.actions {
        placed.actions.push(pos2(x, end_baseline - action.above));
        x += action.width + END_GAP;
    }
    if head.under.is_some() {
        let (_, under_line) = head.under_type();
        let last = laid.rows.len() - 1;
        let mut row_top = top + tops[last] + laid.rows[last].0 + UNDER_GAP;
        for (index, text) in head
            .under_lines(painter, rect.width() - 2.0 * PAD_X, palette)
            .iter()
            .enumerate()
        {
            hint::show(
                ui,
                id.with(("under", index)),
                text,
                left,
                row_top + text.baseline_in(under_line),
                under_line,
                head.under_why,
                palette,
                state,
            );
            row_top += under_line;
        }
    }
    placed
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_head_is_its_padding_its_line_and_its_border() {
        let ctx = crate::charts::testing::context();
        let mut height_of = 0.0;
        let _ = crate::charts::testing::frame(&ctx, 0.0, Vec::new(), |ui| {
            height_of = height(
                ui.painter(),
                320.0,
                &Head {
                    name: "Prozessor",
                    ..Head::default()
                },
                &look::DARK,
            );
        });
        // 9 + 20.296875 + 9 + 1.
        assert!((height_of - 39.296_875).abs() < 1e-4, "{height_of}");
    }

    #[test]
    fn a_remark_too_long_for_the_row_goes_under_the_name() {
        let ctx = crate::charts::testing::context();
        let (mut one, mut two) = (0.0, 0.0);
        let _ = crate::charts::testing::frame(&ctx, 0.0, Vec::new(), |ui| {
            let head = |aside| Head {
                name: "Arbeitsspeicher",
                aside: Some(aside),
                ..Head::default()
            };
            one = height(ui.painter(), 320.0, &head("DDR4"), &look::DARK);
            two = height(
                ui.painter(),
                320.0,
                &head("Kingston KHX1600C10D3/8G · 2 × 8 GiB DDR3-1600"),
                &look::DARK,
            );
        });
        assert!((one - 39.296_875).abs() < 1e-4, "{one}");
        // A second row of small type, 4 px under the first.
        assert!((two - (39.296_875 + 4.0 + 15.937_5)).abs() < 1e-4, "{two}");
    }

    /// The glyph before the name (asked for on 2026-11-21) in the hour's
    /// charts' look - 12 px with 8 px before the name -, inside the name's
    /// line: the head as tall as without it, and the badges moved on by its
    /// room.
    #[test]
    fn a_glyph_before_the_name_keeps_the_height_and_moves_the_badges_on() {
        assert!((GLYPH - 12.0).abs() < 1e-6, "{GLYPH}");
        assert!((GLYPH_GAP - 8.0).abs() < 1e-6, "{GLYPH_GAP}");
        let ctx = crate::charts::testing::context();
        let mut laid = Vec::new();
        let _ = crate::charts::testing::frame(&ctx, 0.0, Vec::new(), |ui| {
            let badge = Inline::of(40.0, 18.0, 13.0);
            let plain = Head {
                name: "Prozessor",
                badges: vec![badge],
                ..Head::default()
            };
            let marked = Head {
                glyph: Some(Icon::Processor),
                ..plain.clone()
            };
            for head in [&plain, &marked] {
                let lay = lay(ui.painter(), 320.0, head, &look::DARK);
                laid.push((lay.height, lay.who_places.clone()));
            }
        });
        let [(plain_height, plain_places), (marked_height, marked_places)] = laid.as_slice() else {
            panic!("{laid:?}");
        };
        assert!((plain_height - marked_height).abs() < 1e-4, "{laid:?}");
        let moved = marked_places[1].1 - plain_places[1].1;
        assert!((moved - (GLYPH + GLYPH_GAP)).abs() < 1e-4, "{moved}");
        assert_eq!(marked_places[1].0, 0, "the badge stays beside the name");
    }

    /// The glyph gives way where the name would not fit beside it: a name
    /// that fits the head alone is not pushed past the card's edge by it.
    #[test]
    fn the_glyph_gives_way_where_the_name_would_not_fit_beside_it() {
        let ctx = crate::charts::testing::context();
        let mut kept = Vec::new();
        let _ = crate::charts::testing::frame(&ctx, 0.0, Vec::new(), |ui| {
            let head = Head {
                name: "Samsung SSD 970 EVO Plus 500GB",
                glyph: Some(Icon::Drives),
                ..Head::default()
            };
            let name = lay(ui.painter(), 320.0, &head, &look::DARK).name.width();
            // Room for the name and the glyph, and for the name alone.
            let both = name + GLYPH + GLYPH_GAP + 2.0 * PAD_X;
            for width in [both, both - 1.0, name + 2.0 * PAD_X] {
                kept.push(lay(ui.painter(), width, &head, &look::DARK).glyph);
            }
        });
        assert_eq!(kept, [Some(Icon::Drives), None, None]);
    }
}
