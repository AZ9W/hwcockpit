// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! What a drive is doing (F-034, ADR-0216).
//!
//! In the form of the temperature block beside it: the name - with the
//! sentence that says what the three readings are and why a sleeping disk
//! has none - and at the far end the share of the time the drive was busy
//! with the hour's mean after it; under them the two rates, each only where
//! the frame has one, the dot between them only where both are; and the
//! hour of the share on the whole scale of a share. No bar and no mark: a
//! drive names no threshold for how busy it may be. A share that is missing
//! is said as missing, and a rate left out - never "0" (ADR-0026).
//!
//! Measured on 2026-10-31: the line 21.25 px,
//! the rates 18.39 two under it - a name, 4 px, the figure in the
//! mono face and its unit after the mono blank; 6 px either side of
//! the dot - and the chart 6 px under them; 106.23 in all.

use egui::{Id, Rect, Ui, pos2, vec2};

use super::reckoning::Activity;
use super::rows::{BLOCK_GAP, Figure, Line};
use super::temperature::{colour, instead};
use crate::charts::hour_chart::{self, Spec};
use crate::look::{Palette, SPACE, size};
use crate::pages::overview::drives::mono_ch;
use crate::pages::overview::figures::said;
use crate::processor::SPARK;
use crate::quality::last_of;
use crate::shell::State;
use crate::shell::text::{Face, Text, line_height};
use crate::words::Words;

/// The rates' line, laid out: each rate's name and figure with its unit,
/// and where each begins. Where the width is too little for both, each
/// stands on a line of its own and the dot is left out - the overview's
/// drive card is that narrow beside its ring (`pages/overview/drives`).
pub(crate) struct Rates {
    parts: Vec<(Text, Text, Text)>,
    dot: Text,
}

impl Rates {
    /// The rates the frame has; nothing where it has neither.
    pub(crate) fn new(
        painter: &egui::Painter,
        activity: &Activity,
        palette: &Palette,
        words: &dyn Words,
    ) -> Option<Self> {
        let rate = |name: &str, (value, unit): &(String, String)| {
            (
                Text::new(painter, name, Face::Body, size::TEXT, 0.0, palette.ink_dim),
                Text::new(painter, value, Face::Mono, size::TEXT, 0.0, palette.ink),
                Text::new(
                    painter,
                    unit,
                    Face::Body,
                    size::TEXT,
                    0.0,
                    palette.ink_faint,
                ),
            )
        };
        let parts: Vec<(Text, Text, Text)> = [
            activity
                .read
                .as_ref()
                .map(|said| rate(words.drive_read_rate(), said)),
            activity
                .written
                .as_ref()
                .map(|said| rate(words.drive_write_rate(), said)),
        ]
        .into_iter()
        .flatten()
        .collect();
        (!parts.is_empty()).then(|| Self {
            parts,
            dot: Text::new(painter, "·", Face::Body, size::TEXT, 0.0, palette.ink_faint),
        })
    }

    /// One line's height: the text's line and the pixel the mono face
    /// reaches under it.
    fn line() -> f32 {
        line_height(size::TEXT) + 1.0
    }

    /// One rate's width: its name, 4 px, its figure, the mono blank and
    /// its unit.
    fn part_width((name, value, unit): &(Text, Text, Text)) -> f32 {
        name.width() + SPACE[1] + value.width() + mono_ch(size::TEXT) + unit.width()
    }

    /// The width of the rates on one line, 6 px either side of the dot.
    pub(crate) fn width(&self) -> f32 {
        let dots = self.parts.len().saturating_sub(1);
        #[expect(clippy::cast_precision_loss, reason = "two rates at the most")]
        let between = dots as f32 * (2.0 * SPACE[2] + self.dot.width());
        self.parts.iter().map(Self::part_width).sum::<f32>() + between
    }

    /// Whether both stand on one line at `width`.
    fn one_line(&self, width: f32) -> bool {
        self.width() <= width + 0.01
    }

    /// How tall they come out at `width`.
    pub(crate) fn height(&self, width: f32) -> f32 {
        if self.one_line(width) {
            Self::line()
        } else {
            #[expect(clippy::cast_precision_loss, reason = "two rates at the most")]
            let lines = self.parts.len() as f32;
            lines * Self::line()
        }
    }

    /// Paints them from `x` and `top`, no wider than `width`.
    pub(crate) fn paint(&self, painter: &egui::Painter, x: f32, top: f32, width: f32) {
        let one = self.one_line(width);
        let mut baseline = top + self.dot.baseline_in(line_height(size::TEXT));
        let mut at = x;
        for (index, (name, value, unit)) in self.parts.iter().enumerate() {
            if index > 0 {
                if one {
                    at += SPACE[2];
                    self.dot.paint_on_baseline(painter, at, baseline);
                    at += self.dot.width() + SPACE[2];
                } else {
                    at = x;
                    baseline += Self::line();
                }
            }
            name.paint_on_baseline(painter, at, baseline);
            at += name.width() + SPACE[1];
            value.paint_on_baseline(painter, at, baseline);
            at += value.width() + mono_ch(size::TEXT);
            unit.paint_on_baseline(painter, at, baseline);
            at += unit.width();
        }
    }
}

/// Draws the block from `x` and `top`, `width` wide; says how tall it came
/// out.
#[expect(
    clippy::too_many_arguments,
    reason = "the block's place, what it draws and the frame's state"
)]
pub(super) fn show(
    ui: &Ui,
    id: Id,
    x: f32,
    top: f32,
    width: f32,
    activity: &Activity,
    now: u64,
    palette: &Palette,
    words: &dyn Words,
    state: &mut State,
) -> f32 {
    let painter = ui.painter().clone();
    let charted = !activity.chart.runs.is_empty();
    let figure = match activity.busy.or_else(|| last_of(activity.quality.as_ref())) {
        Some(shown) => Figure::Value {
            figure: words.reading(Some(shown), "load"),
            unit: words.unit("load", Some(shown)),
            quality: activity.quality.as_ref(),
        },
        None => Figure::Missing(activity.quality.as_ref()),
    };
    let mean: &[_] = if charted { &activity.facts } else { &[] };
    let line = Line::new(
        &painter,
        words.drive_activity(),
        Some(words.drive_activity_why()),
        &figure,
        mean,
        now,
        palette,
        words,
    );
    let mut y = top + line.show(ui, id.with("line"), x, top, width, palette, state);
    if let Some(rates) = Rates::new(&painter, activity, palette, words) {
        y += BLOCK_GAP;
        rates.paint(&painter, x, y, width);
        y += rates.height(width);
    }
    if charted {
        y += BLOCK_GAP + SPACE[2];
        let say = |value: f64| said(Some(value), "load", words);
        hour_chart::show(
            ui,
            Rect::from_min_size(pos2(x, y), vec2(width, hour_chart::HEIGHT)),
            &Spec {
                id: id.with("hour"),
                chart: &activity.chart,
                frame: SPARK,
                colour: colour(palette),
                moments: &[],
                say: &say,
            },
            palette,
            &mut state.focus,
            words,
        );
        y += crate::pages::overview::processor::chart_height(&activity.chart);
    } else if !activity.facts.is_empty() {
        y += BLOCK_GAP + SPACE[2];
        y += instead(&painter, x, y, width, &activity.facts, palette);
    }
    y - top
}

/// The parts of the block a test asks for: the figure as written, and each
/// rate's name and figure with its unit.
#[cfg(test)]
pub(super) fn said_of(
    activity: &Activity,
    words: &dyn Words,
) -> (Option<String>, Vec<(String, String)>) {
    let figure = activity
        .busy
        .or_else(|| last_of(activity.quality.as_ref()))
        .map(|shown| {
            format!(
                "{} {}",
                words.reading(Some(shown), "load"),
                words.unit("load", Some(shown))
            )
        });
    let rates = [
        activity.read.as_ref().map(|(value, unit)| {
            (
                words.drive_read_rate().to_owned(),
                format!("{value} {unit}"),
            )
        }),
        activity.written.as_ref().map(|(value, unit)| {
            (
                words.drive_write_rate().to_owned(),
                format!("{value} {unit}"),
            )
        }),
    ]
    .into_iter()
    .flatten()
    .collect();
    (figure, rates)
}

#[cfg(test)]
mod tests {
    //! The share busy as the figure, the
    //! two rates each only where it is handed one, and a share that is
    //! missing said as missing.

    use super::*;
    use crate::charts::hourchart::HourChart;
    use crate::words::Speech;
    use crate::words::locale::Locale;

    fn an_activity() -> Activity {
        Activity {
            busy: Some(37.0),
            quality: None,
            read: Some(("12,3".to_owned(), "MiB/s".to_owned())),
            written: Some(("512".to_owned(), "KiB/s".to_owned())),
            chart: HourChart::default(),
            facts: Vec::new(),
        }
    }

    #[test]
    fn the_share_busy_is_the_figure_and_each_rate_only_where_it_is_handed_one() {
        let speech = Speech::new(Locale::restore(Some("de"), None, "de-DE"));
        let (figure, rates) = said_of(&an_activity(), &*speech);
        assert_eq!(figure.as_deref(), Some("37,0 %"));
        assert_eq!(
            rates,
            [
                ("Lesen".to_owned(), "12,3 MiB/s".to_owned()),
                ("Schreiben".to_owned(), "512 KiB/s".to_owned()),
            ]
        );
        let no_read = Activity {
            read: None,
            ..an_activity()
        };
        assert_eq!(
            said_of(&no_read, &*speech).1,
            [("Schreiben".to_owned(), "512 KiB/s".to_owned())]
        );
        let no_write = Activity {
            written: None,
            ..an_activity()
        };
        assert_eq!(
            said_of(&no_write, &*speech).1,
            [("Lesen".to_owned(), "12,3 MiB/s".to_owned())]
        );
        let neither = Activity {
            read: None,
            written: None,
            ..an_activity()
        };
        assert_eq!(said_of(&neither, &*speech).1.len(), 0);
        let ctx = crate::charts::testing::context();
        crate::charts::testing::frame(&ctx, 0.0, Vec::new(), |ui| {
            assert!(Rates::new(ui.painter(), &neither, &crate::look::DARK, &*speech).is_none());
            let both = Rates::new(ui.painter(), &an_activity(), &crate::look::DARK, &*speech);
            assert_eq!(both.map(|rates| rates.parts.len()), Some(2));
        });
    }

    /// Both rates on one line with the dot between them where the width has
    /// room for them, each on a line of its own and no dot where it has not
    /// - as narrow as the overview's drive card beside its ring.
    #[test]
    fn the_rates_stand_on_lines_of_their_own_where_one_is_too_narrow() {
        let speech = Speech::new(Locale::restore(Some("de"), None, "de-DE"));
        let ctx = crate::charts::testing::context();
        let mut wide = 0.0;
        let painted = |width: f32| {
            crate::charts::testing::frame(&ctx, 0.0, Vec::new(), |ui| {
                if let Some(rates) =
                    Rates::new(ui.painter(), &an_activity(), &crate::look::DARK, &*speech)
                {
                    rates.paint(ui.painter(), 0.0, 0.0, width);
                }
            })
        };
        crate::charts::testing::frame(&ctx, 0.0, Vec::new(), |ui| {
            let rates = Rates::new(ui.painter(), &an_activity(), &crate::look::DARK, &*speech)
                .expect("two rates");
            wide = rates.width();
            assert!((rates.height(wide) - Rates::line()).abs() < f32::EPSILON);
            assert!((rates.height(wide - 1.0) - 2.0 * Rates::line()).abs() < f32::EPSILON);
        });
        let one = crate::charts::testing::texts(&painted(wide));
        assert!(one.iter().any(|(text, _)| text == "·"), "{one:?}");
        // The lines: the texts' middles, a line more wherever two lie more
        // than 8 px apart.
        let lines = |texts: &[(String, Rect)]| {
            let mut middles: Vec<f32> = texts.iter().map(|(_, rect)| rect.center().y).collect();
            middles.sort_by(f32::total_cmp);
            1 + middles
                .windows(2)
                .filter(|pair| pair[1] - pair[0] > 8.0)
                .count()
        };
        assert_eq!(lines(&one), 1, "{one:?}");
        let two = crate::charts::testing::texts(&painted(wide - 1.0));
        assert!(!two.iter().any(|(text, _)| text == "·"), "{two:?}");
        assert_eq!(lines(&two), 2, "{two:?}");
    }

    #[test]
    fn a_missing_share_is_said_as_missing_and_not_nought() {
        let speech = Speech::new(Locale::restore(Some("de"), None, "de-DE"));
        let missing = Activity {
            busy: None,
            read: None,
            written: None,
            ..an_activity()
        };
        let (figure, rates) = said_of(&missing, &*speech);
        assert_eq!(figure, None);
        assert_eq!(rates.len(), 0);
        assert_eq!(speech.no_reading(), "Gerade kein gültiger Messwert.");
    }
}
