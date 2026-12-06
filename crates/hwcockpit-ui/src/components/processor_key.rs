// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! One field of a row of readings.
//!
//! Two rows, which the row of fields lines up across its fields: the face -
//! the name in the small capitals with its tip, the figure in the big mono
//! type with its unit and the mark of a stale reading, and the hour's mean
//! at the far end of that line - and under it the hour as a small chart
//! (`charts/hour_chart.rs`), or the hour's three facts where the record
//! holds too little for a chart, or the sentence of a field with nothing in
//! it at all.
//!
//! **Laid out**: the face padded 10 px above and 14 px beside, the name and
//! the line 2 px apart; the chart's row padded 6 px above, 14 px beside and
//! 10 px below. Measured on 2026-10-31: a face of 56.81 px
//! where one name in the row carries a tip (the tip's words are a pixel
//! taller), a chart's row of 72.59.

use egui::{Id, Painter, Rect, Ui, pos2, vec2};

use crate::charts::hour_chart::{self, Spec};
use crate::charts::marks::Moment;
use crate::components::hint;
use crate::components::value_mark::ValueMark;
use crate::look::{Palette, SPACE, size};
use crate::processor::{Fact, Key, SPARK, said};
use crate::quality::figure_why;
use crate::shell::State;
use crate::shell::text::{Face, Text, line_height, wrapped};
use crate::words::Words;

/// The name's letter spacing, 0.06 em at `size::CAPS`.
const LABEL_SPACING: f32 = 0.06 * size::CAPS;

/// The face's padding above, and the field's beside.
const FACE_TOP: f32 = SPACE[4];
const SIDE: f32 = SPACE[6];

/// The chart's row: padding above and below.
const CHART_TOP: f32 = SPACE[2];
const CHART_BOTTOM: f32 = SPACE[4];

/// The gap between the figure and its unit and mark (6 px), and between the
/// figure's line and the facts (10 px).
const HERO_GAP: f32 = SPACE[2];
const LINE_GAP: f32 = SPACE[4];

/// The big figure's line, 1.1 times its size.
fn big_line() -> f32 {
    (size::BIG * 1.1 * 64.0).floor() / 64.0
}

/// A note's line, 1.5 times its size.
fn note_line() -> f32 {
    (size::SMALL * 1.5 * 64.0).floor() / 64.0
}

fn label(painter: &Painter, key: &Key, palette: &Palette) -> Text {
    Text::new(
        painter,
        &key.label.to_uppercase(),
        Face::Semibold,
        size::CAPS,
        LABEL_SPACING,
        palette.ink_faint,
    )
}

/// The name's row: a pixel taller where it carries a tip, whose dotted line
/// stands under the words.
fn label_height(key: &Key) -> f32 {
    line_height(size::CAPS) + if key.why.is_some() { 1.0 } else { 0.0 }
}

/// The figure's pieces: the figure, its unit, the mark of a stale reading.
struct Hero {
    big: Text,
    unit: Option<Text>,
    mark: Option<ValueMark>,
}

impl Hero {
    fn of(painter: &Painter, key: &Key, now: u64, palette: &Palette, words: &dyn Words) -> Self {
        Self {
            big: Text::new(
                painter,
                &key.figure,
                Face::Mono,
                size::BIG,
                0.0,
                if key.silent {
                    palette.ink_faint
                } else {
                    palette.ink
                },
            ),
            unit: (!key.si.is_empty()).then(|| {
                Text::new(
                    painter,
                    &key.si,
                    Face::Body,
                    size::SMALL,
                    0.0,
                    palette.ink_faint,
                )
            }),
            mark: ValueMark::new(
                painter,
                None,
                key.quality.as_ref(),
                false,
                now,
                true,
                palette,
                words,
            ),
        }
    }

    fn width(&self) -> f32 {
        self.big.width()
            + self
                .unit
                .as_ref()
                .map_or(0.0, |unit| HERO_GAP + unit.width())
            + self
                .mark
                .as_ref()
                .map_or(0.0, |mark| HERO_GAP + mark.width())
    }
}

/// The facts as a row of name and value pairs.
fn facts_texts(painter: &Painter, facts: &[Fact], palette: &Palette) -> Vec<(Text, Text)> {
    facts
        .iter()
        .map(|fact| {
            (
                Text::new(
                    painter,
                    &fact.name,
                    Face::Body,
                    size::SMALL,
                    0.0,
                    palette.ink_faint,
                ),
                Text::new(
                    painter,
                    &fact.value,
                    Face::Mono,
                    size::SMALL,
                    0.0,
                    palette.ink_dim,
                ),
            )
        })
        .collect()
}

fn facts_width(texts: &[(Text, Text)]) -> f32 {
    let pairs: f32 = texts
        .iter()
        .map(|(name, value)| name.width() + SPACE[1] + value.width())
        .sum();
    #[expect(clippy::cast_precision_loss, reason = "three facts at the most")]
    let gaps = texts.len().saturating_sub(1) as f32 * SPACE[4];
    pairs + gaps
}

/// Whether the hour is drawn as a chart.
fn charted(key: &Key) -> bool {
    !key.hour.runs.is_empty()
}

/// Whether the mean stands on the figure's line, and whether it fits there.
fn mean_beside(
    painter: &Painter,
    inner: f32,
    key: &Key,
    now: u64,
    palette: &Palette,
    words: &dyn Words,
) -> Option<bool> {
    if !charted(key) || key.facts.is_empty() {
        return None;
    }
    let hero = Hero::of(painter, key, now, palette, words);
    let facts = facts_texts(painter, &key.facts, palette);
    Some(hero.width() + LINE_GAP + facts_width(&facts) <= inner + 0.01)
}

/// How tall the face comes out at a field's width.
pub(crate) fn face_height(
    painter: &Painter,
    width: f32,
    key: &Key,
    now: u64,
    palette: &Palette,
    words: &dyn Words,
) -> f32 {
    let inner = width - 2.0 * SIDE;
    let wrapped_mean = mean_beside(painter, inner, key, now, palette, words) == Some(false);
    FACE_TOP
        + label_height(key)
        + SPACE[0]
        + big_line()
        + if wrapped_mean {
            line_height(size::SMALL)
        } else {
            0.0
        }
}

/// How tall the chart's row comes out at a field's width.
pub(crate) fn chart_height(painter: &Painter, width: f32, key: &Key, palette: &Palette) -> f32 {
    let inner = width - 2.0 * SIDE;
    let content = if charted(key) {
        crate::pages::overview::processor::chart_height(&key.hour)
    } else if !key.facts.is_empty() {
        #[expect(clippy::cast_precision_loss, reason = "a line or two")]
        let lines = facts_lines(painter, inner, &key.facts, palette).len() as f32;
        lines * line_height(size::SMALL)
    } else if key.silent {
        key.blank.as_deref().map_or(0.0, |blank| {
            #[expect(clippy::cast_precision_loss, reason = "a few lines")]
            let lines = wrapped(
                painter,
                blank,
                Face::Body,
                size::SMALL,
                palette.ink_faint,
                inner,
                0.0,
            )
            .len() as f32;
            lines * note_line()
        })
    } else {
        0.0
    };
    CHART_TOP + content + CHART_BOTTOM
}

/// The facts broken into lines where the row is too narrow for them.
fn facts_lines(
    painter: &Painter,
    inner: f32,
    facts: &[Fact],
    palette: &Palette,
) -> Vec<Vec<(Text, Text)>> {
    let mut lines: Vec<Vec<(Text, Text)>> = Vec::new();
    let mut used = 0.0;
    for pair in facts_texts(painter, facts, palette) {
        let wide = pair.0.width() + SPACE[1] + pair.1.width();
        match lines.last_mut() {
            Some(line) if used + SPACE[4] + wide <= inner + 0.01 => {
                used += SPACE[4] + wide;
                line.push(pair);
            }
            _ => {
                used = wide;
                lines.push(vec![pair]);
            }
        }
    }
    lines
}

/// Paints a line of facts from `x` on a baseline.
fn paint_facts(painter: &Painter, x: f32, baseline: f32, line: &[(Text, Text)]) {
    let mut at = x;
    for (name, value) in line {
        name.paint_on_baseline(painter, at, baseline);
        at += name.width() + SPACE[1];
        value.paint_on_baseline(painter, at, baseline);
        at += value.width() + SPACE[4];
    }
}

/// Where a field stands and how tall its two rows are, as its row of fields
/// lined them up.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Place {
    pub(crate) rect: Rect,
    pub(crate) face: f32,
}

/// The least width of a field in a row of readings (`minmax(152px, 1fr)`).
pub(crate) const LEAST: f32 = 152.0;

/// How many fields of a row stand abreast and how wide each is, as
/// `repeat(auto-fit, minmax(152px, 1fr))` with one-pixel gaps lays them.
pub(crate) fn tracks(width: f32, count: usize) -> (usize, f32) {
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "a handful of tracks"
    )]
    let fit = (((width + 1.0) / (LEAST + 1.0)).floor() as usize).max(1);
    let abreast = fit.min(count.max(1));
    #[expect(clippy::cast_precision_loss, reason = "a handful of tracks")]
    let wide = (width - (abreast as f32 - 1.0)) / abreast as f32;
    (abreast, wide)
}

/// A row of readings under a card's head (the processor's page's and a
/// graphics unit's, the same on both): its fields in rows,
/// the two rows of each field lined up across the row, the one-pixel gaps
/// and the hairline under it in `line_soft`, the fields named in
/// `momented` with `moments` across their hour. Drawn from the top left of
/// `at` across its width; says how tall it came out.
#[expect(
    clippy::too_many_arguments,
    reason = "the row's place, its fields, their moments and the frame's state"
)]
pub(crate) fn row(
    ui: &Ui,
    id: Id,
    at: Rect,
    fields: &[Key],
    moments: &[Moment],
    momented: &[&str],
    now: u64,
    palette: &Palette,
    words: &dyn Words,
    state: &mut State,
) -> f32 {
    let painter = ui.painter();
    let (left, top, width) = (at.min.x, at.min.y, at.width());
    let (abreast, wide) = tracks(width, fields.len());
    let mut y = top;
    let mut places = Vec::new();
    for chunk in fields.chunks(abreast) {
        let face = chunk
            .iter()
            .map(|key| face_height(painter, wide, key, now, palette, words))
            .fold(0.0, f32::max);
        let chart = chunk
            .iter()
            .map(|key| chart_height(painter, wide, key, palette))
            .fold(0.0, f32::max);
        for (index, key) in chunk.iter().enumerate() {
            #[expect(clippy::cast_precision_loss, reason = "a handful of tracks")]
            let x = left + index as f32 * (wide + 1.0);
            places.push((
                Place {
                    rect: Rect::from_min_size(pos2(x, y), vec2(wide, face + chart)),
                    face,
                },
                key,
            ));
        }
        y += face + chart + 1.0;
    }
    // The row's ground shows between the fields, and under them.
    let height = y - top;
    painter.rect_filled(
        crate::shell::snapped(
            ui,
            Rect::from_min_size(pos2(left, top), vec2(width, height)),
        ),
        0.0,
        palette.line_soft,
    );
    for (place, key) in places {
        show(
            ui,
            id.with(key.key),
            place,
            key,
            if momented.contains(&key.key) {
                moments
            } else {
                &[]
            },
            now,
            palette,
            words,
            state,
        );
    }
    height
}

/// Draws the field in `place` - its ground, its face and its chart.
#[expect(
    clippy::too_many_arguments,
    clippy::too_many_lines,
    reason = "the field, its place, its moments and the frame's state"
)]
pub(crate) fn show(
    ui: &Ui,
    id: Id,
    place: Place,
    key: &Key,
    moments: &[Moment],
    now: u64,
    palette: &Palette,
    words: &dyn Words,
    state: &mut State,
) {
    let painter = ui.painter();
    let rect = place.rect;
    painter.rect_filled(crate::shell::snapped(ui, rect), 0.0, palette.bg_panel);
    let colour = key.tone.colour(palette);
    let left = rect.min.x + SIDE;
    let inner = rect.width() - 2.0 * SIDE;
    let mut y = rect.min.y + FACE_TOP;

    // The name, with its tip where it has one.
    let caps = line_height(size::CAPS);
    let name = label(painter, key, palette);
    hint::show(
        ui,
        id.with("label"),
        &name,
        left,
        y + name.baseline_in(caps),
        caps,
        key.why.as_deref(),
        palette,
        state,
    );
    y += label_height(key) + SPACE[0];

    // The figure's line, and the mean at its far end where it fits.
    let line = big_line();
    let hero = Hero::of(painter, key, now, palette, words);
    let baseline = y + hero.big.baseline_in(line);
    let why = figure_why(None, key.quality.as_ref(), now, words);
    hint::show(
        ui,
        id.with("figure"),
        &hero.big,
        left,
        baseline,
        line,
        why.as_deref(),
        palette,
        state,
    );
    let mut x = left + hero.big.width();
    if let Some(unit) = &hero.unit {
        x += HERO_GAP;
        unit.paint_on_baseline(painter, x, baseline);
        x += unit.width();
    }
    if let Some(mark) = &hero.mark {
        x += HERO_GAP;
        mark.show(
            ui,
            id.with("mark"),
            pos2(x, baseline - mark.baseline()),
            palette,
            state,
        );
    }
    match mean_beside(painter, inner, key, now, palette, words) {
        Some(true) => {
            let facts = facts_texts(painter, &key.facts, palette);
            paint_facts(
                painter,
                left + inner - facts_width(&facts),
                baseline,
                &facts,
            );
        }
        Some(false) => {
            let small = line_height(size::SMALL);
            let facts = facts_texts(painter, &key.facts, palette);
            let top = y + line;
            if let Some((name, _)) = facts.first() {
                paint_facts(painter, left, top + name.baseline_in(small), &facts);
            }
        }
        None => {}
    }

    // The chart's row.
    let top = rect.min.y + place.face + CHART_TOP;
    if charted(key) {
        let kind = match key.key {
            "npu" => "load",
            "memory" => "data",
            other => other,
        };
        let say = |value: f64| {
            if key.plain {
                crate::pages::overview::figures::said(Some(value), kind, words)
            } else {
                said(Some(value), kind, words)
            }
        };
        hour_chart::show(
            ui,
            Rect::from_min_size(pos2(left, top), vec2(inner, hour_chart::HEIGHT)),
            &Spec {
                id: id.with("hour"),
                chart: &key.hour,
                frame: SPARK,
                colour,
                moments,
                say: &say,
            },
            palette,
            &mut state.focus,
            words,
        );
    } else if !key.facts.is_empty() {
        let small = line_height(size::SMALL);
        let mut at = top;
        for line in facts_lines(painter, inner, &key.facts, palette) {
            if let Some((name, _)) = line.first() {
                paint_facts(painter, left, at + name.baseline_in(small), &line);
            }
            at += small;
        }
    } else if key.silent
        && let Some(blank) = &key.blank
    {
        let mut at = top;
        for text in wrapped(
            painter,
            blank,
            Face::Body,
            size::SMALL,
            palette.ink_faint,
            inner,
            0.0,
        ) {
            text.paint_in_line(painter, pos2(left, at), note_line());
            at += note_line();
        }
    }
}

#[cfg(test)]
mod tests {
    //! One field drawn on its own - the reading with the mean on its line,
    //! then the chart, with the drawing in the second and in no other, and no
    //! word of the reading inside the chart - read off what it paints and
    //! what a screen reader is told. Which row a text is in is asked of where
    //! it stands: above the face's foot, or below it.

    use egui::accesskit::Role;
    use egui::{Event, Id, Rect, pos2, vec2};

    use super::*;
    use crate::charts::hourchart::{HourChart, clock, hour_chart_of};
    use crate::charts::spark::Hour;
    use crate::charts::testing::{context, key as pressed, read, texts, told};
    use crate::look::DARK;
    use crate::preferences::Preferences;
    use crate::processor::{Ink, facts_in_words};
    use crate::words::Speech;
    use crate::words::locale::Locale;

    /// When the hour of the tests begins.
    const FROM: f64 = 1_700_000_000.0;

    /// An hour of six readings, the lowest 41 and the highest 67,5.
    const VALUES: [f64; 6] = [41.0, 48.0, 67.5, 60.0, 52.0, 54.0];

    /// How wide the field is drawn.
    const WIDE: f32 = 300.0;

    fn speech() -> Speech {
        Speech::new(Locale::restore(Some("de"), None, "de-DE"))
    }

    fn id() -> Id {
        Id::NULL.with("key")
    }

    /// The three numbers of that hour, as the reckoning writes them.
    fn three() -> Vec<Fact> {
        [("min", "41,0 °C"), ("max", "67,5 °C"), ("Ø", "53,8 °C")]
            .into_iter()
            .map(|(name, value)| Fact {
                name: name.to_owned(),
                value: value.to_owned(),
            })
            .collect()
    }

    /// That hour as the chart of a field (`HOUR`).
    fn the_hour(speech: &Speech) -> HourChart {
        let moments: Vec<f64> = (0..6).map(|at| FROM + f64::from(at)).collect();
        let values: Vec<Option<f64>> = VALUES.into_iter().map(Some).collect();
        let words: &dyn Words = &**speech;
        hour_chart_of(
            "Temperatur",
            Hour {
                moments: &moments,
                values: &values,
                span: None,
                before: None,
            },
            10.0,
            SPARK,
            None,
            &|value| said(Some(value), "temperature", words),
            &|value| words.reading(Some(value), "temperature"),
            words,
        )
    }

    /// A field with a reading, the chart of its hour and the hour's mean in
    /// words.
    fn a_key(speech: &Speech) -> Key {
        let hour = the_hour(speech);
        Key {
            key: "temperature",
            label: "Temperatur".to_owned(),
            why: None,
            blank: None,
            figure: "54,0".to_owned(),
            si: "°C".to_owned(),
            silent: false,
            quality: None,
            facts: facts_in_words(three(), &hour, &**speech),
            tone: Ink::Series(1),
            hour,
            plain: false,
        }
    }

    /// The same field without its hour (`NO_HOUR`).
    fn without_hour(speech: &Speech, facts: Vec<Fact>) -> Key {
        let hour = HourChart::default();
        Key {
            facts: facts_in_words(facts, &hour, &**speech),
            hour,
            ..a_key(speech)
        }
    }

    /// What one frame of the field drew: every text with its box, what a
    /// screen reader was told, and where the face ends and the field.
    struct Drawn {
        texts: Vec<(String, Rect)>,
        /// Each text with the colour it was laid out in.
        inks: Vec<(String, Option<egui::Color32>)>,
        tree: egui_kittest::kittest::State,
        face_foot: f32,
        foot: f32,
    }

    impl Drawn {
        /// The texts above the face's foot.
        fn face(&self) -> Vec<&str> {
            self.texts
                .iter()
                .filter(|(_, rect)| rect.max.y <= self.face_foot + 0.5)
                .map(|(text, _)| text.as_str())
                .collect()
        }

        /// The texts below it.
        fn chart(&self) -> Vec<&str> {
            self.texts
                .iter()
                .filter(|(_, rect)| rect.min.y >= self.face_foot - 0.5)
                .map(|(text, _)| text.as_str())
                .collect()
        }

        fn rect_of(&self, said: &str) -> Rect {
            self.texts
                .iter()
                .find(|(text, _)| text == said)
                .map_or_else(
                    || panic!("no {said:?} in {:?}", self.texts),
                    |(_, rect)| *rect,
                )
        }

        /// The chart's slider, as a screen reader is told it.
        fn sliders(&self) -> usize {
            read(&self.tree)
                .into_iter()
                .filter(|(role, _, _)| *role == Role::Slider)
                .count()
        }
    }

    /// Draws the field at the top left, `frames` of them with these events
    /// first, as [`told`] runs a frame.
    fn drawn_after(key: &Key, before: Vec<Vec<Event>>) -> Drawn {
        let speech = speech();
        let ctx = context();
        let mut state = State::from_preferences(&Preferences::default());
        state.speech = speech;
        let mut place = None;
        let mut draw = |ui: &Ui| {
            let painter = ui.painter();
            let face = face_height(painter, WIDE, key, 0, &DARK, &*speech);
            let chart = chart_height(painter, WIDE, key, &DARK);
            let at = Place {
                rect: Rect::from_min_size(pos2(0.0, 0.0), vec2(WIDE, face + chart)),
                face,
            };
            place = Some(at);
            show(ui, id(), at, key, &[], 0, &DARK, &*speech, &mut state);
        };
        for (time, events) in before.into_iter().enumerate() {
            #[expect(clippy::cast_precision_loss, reason = "a few frames")]
            let time = time as f64 * 0.1;
            crate::charts::testing::frame(&ctx, time, events, &mut draw);
            ctx.memory_mut(|memory| memory.request_focus(id().with("hour")));
        }
        let (shapes, tree) = told(&ctx, 1.0, Vec::new(), &mut draw);
        let place = place.unwrap_or_else(|| panic!("drawn"));
        let inks = shapes
            .iter()
            .filter_map(|shape| match &shape.shape {
                egui::Shape::Text(text) => Some((
                    text.galley.text().to_owned(),
                    text.galley
                        .job
                        .sections
                        .first()
                        .map(|section| section.format.color),
                )),
                _ => None,
            })
            .collect();
        Drawn {
            inks,
            texts: texts(&shapes),
            tree,
            face_foot: place.face,
            foot: place.rect.max.y,
        }
    }

    fn drawn(key: &Key) -> Drawn {
        drawn_after(key, Vec::new())
    }

    #[test]
    fn is_two_parts_one_after_the_other_the_reading_and_the_chart() {
        let speech = speech();
        let field = drawn(&a_key(&speech));
        let face = field.face();
        assert_eq!(face[..3], ["TEMPERATUR", "54,0", "°C"], "{face:?}");
        // The chart under the face, with its axis and its time.
        let chart = field.chart();
        assert!(chart.contains(&"jetzt"), "{chart:?}");
        assert_eq!(field.sliders(), 1);
        // No strip under the chart: nothing below its row.
        assert!(
            field
                .texts
                .iter()
                .all(|(_, rect)| rect.max.y <= field.foot + 0.5),
            "{:?}",
            field.texts
        );
    }

    #[test]
    fn says_the_mean_on_the_line_of_the_figure_after_it() {
        let speech = speech();
        let field = drawn(&a_key(&speech));
        let figure = field.rect_of("54,0");
        let name = field.rect_of("Ø");
        let mean = field.rect_of("53,8 °C");
        // On the figure's line, after it and after its unit.
        assert!(name.min.x > field.rect_of("°C").max.x, "{name:?}");
        assert!(mean.min.x > name.max.x);
        for part in [name, mean] {
            assert!(
                part.min.y >= figure.min.y && part.max.y <= figure.max.y + 0.5,
                "{part:?} {figure:?}"
            );
        }
        // Not inside the figure's own run of text, and nowhere else.
        assert_eq!(
            field.texts.iter().filter(|(text, _)| text == "Ø").count(),
            1
        );
        assert_eq!(
            field
                .texts
                .iter()
                .filter(|(text, _)| text == "53,8 °C")
                .count(),
            1
        );
    }

    #[test]
    fn draws_the_hour_as_a_chart_under_the_figure_and_behind_nothing() {
        let speech = speech();
        let field = drawn(&a_key(&speech));
        // One drawing, in the chart's part, 240 by 34 (`SPARK`).
        assert_eq!(field.sliders(), 1);
        assert!((SPARK.width - 240.0).abs() < f64::EPSILON);
        assert!((SPARK.height - 34.0).abs() < f64::EPSILON);
        // Nothing the face says in words lies in the chart's part.
        let chart = field.chart();
        for said in ["TEMPERATUR", "54,0", "°C", "Ø", "53,8 °C"] {
            assert!(!chart.contains(&said), "{said} {chart:?}");
        }
    }

    #[test]
    fn says_the_hour_s_lowest_and_highest_on_the_chart_s_axis_and_not_a_second_time() {
        let speech = speech();
        let field = drawn(&a_key(&speech));
        let chart = field.chart();
        let figures: Vec<&str> = chart
            .iter()
            .copied()
            .filter(|text| ["67,5", "41,0"].contains(text))
            .collect();
        assert_eq!(figures, ["67,5", "41,0"]);
        // The only fact said in words is the mean.
        let all: Vec<&str> = field.texts.iter().map(|(text, _)| text.as_str()).collect();
        assert!(!all.contains(&"min") && !all.contains(&"max"), "{all:?}");
    }

    #[test]
    fn says_when_the_record_begins_under_the_chart_and_jetzt_at_its_end() {
        let speech = speech();
        let field = drawn(&a_key(&speech));
        let chart = field.chart();
        let times: Vec<&str> = chart
            .iter()
            .copied()
            .filter(|text| ["vor 5 s", "jetzt"].contains(text))
            .collect();
        assert_eq!(times, ["vor 5 s", "jetzt"]);
        assert!(field.rect_of("vor 5 s").max.x < field.rect_of("jetzt").min.x);
    }

    #[test]
    fn marks_a_reading_of_the_hour_for_the_arrow_keys_and_leaves_the_big_figure_alone() {
        let speech = speech();
        let field = drawn_after(
            &a_key(&speech),
            vec![Vec::new(), Vec::new(), vec![pressed(egui::Key::Home)]],
        );
        let label = format!("41,0 °C · {}", clock(&*speech, FROM));
        assert!(field.chart().contains(&label.as_str()), "{:?}", field.texts);
        // The figure of the field is the reading of now, whatever the mark
        // says, and so is the mean beside it.
        let face = field.face();
        assert!(
            face.contains(&"54,0") && face.contains(&"53,8 °C"),
            "{face:?}"
        );
    }

    #[test]
    fn puts_all_three_numbers_in_the_chart_s_place_where_the_record_holds_too_little_for_a_chart() {
        let speech = speech();
        let field = drawn(&without_hour(&speech, three()));
        assert_eq!(field.sliders(), 0);
        let face = field.face();
        assert!(!face.contains(&"Ø") && !face.contains(&"min"), "{face:?}");
        let chart = field.chart();
        assert_eq!(
            chart,
            ["min", "41,0 °C", "max", "67,5 °C", "Ø", "53,8 °C"],
            "{chart:?}"
        );
    }

    #[test]
    fn keeps_the_chart_s_part_where_the_hour_holds_nothing_so_the_rows_stay_rows() {
        let speech = speech();
        let key = without_hour(&speech, Vec::new());
        let field = drawn(&key);
        // The chart's row still takes its height, and holds nothing.
        assert!(field.foot - field.face_foot >= CHART_TOP + CHART_BOTTOM - 0.01);
        assert_eq!(field.chart(), Vec::<&str>::new());
        assert_eq!(field.sliders(), 0);
        assert!(
            field
                .texts
                .iter()
                .all(|(text, _)| text != "Ø" && text != "min")
        );
    }

    #[test]
    fn says_in_the_chart_s_place_why_a_field_has_neither_a_reading_nor_an_hour() {
        let speech = speech();
        let blank = "Der Prozessor meldet keine Temperatur.";
        let key = Key {
            figure: "–".to_owned(),
            si: String::new(),
            silent: true,
            blank: Some(blank.to_owned()),
            ..without_hour(&speech, Vec::new())
        };
        let field = drawn(&key);
        assert_eq!(field.chart(), [blank]);
        assert!(!field.face().contains(&blank));
        // The figure is drawn dim, as a silent field's is.
        assert!(field.face().contains(&"–"));
        assert_eq!(
            field
                .inks
                .iter()
                .find(|(text, _)| text == "–")
                .and_then(|(_, ink)| *ink),
            Some(DARK.ink_faint)
        );
    }
}
