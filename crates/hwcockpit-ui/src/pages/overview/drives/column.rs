// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The second column of a drive's card (F-034, asked for on 2026-11-21):
//! what the drive has left of its life and what it is doing, beside the
//! ring and its rows where the card is wide enough for both and under them
//! where it is not (`drives.rs`).
//!
//! **Lebensdauer**: the share of its rated life the drive has left, in
//! whole per cent as the drive counts it - "97 % übrig" - with a bar of that
//! share; under the bar the spare blocks and the threshold the drive names
//! for them, where it keeps them, and, where a maker's profile read the
//! life, that profile and its attribute (ADR-0162, decision 3). The same
//! readings and the same rule as the drives' page (`pages/storage/health.rs`,
//! `spare.rs`): an NVMe drive's from its health log, a SATA drive's from its
//! maker's profile; a drive that did not answer or keeps no life counter -
//! a hard disk, a USB stick - has no block at all, and the drives' page says
//! why.
//!
//! **Aktivität**: the share of the time the drive was busy - "4,0 %
//! ausgelastet" -, the read and write rates each only where the frame has
//! one (`Rates` of `pages/storage/activity.rs`), and the hour of the share as
//! the small chart the processor's and the graphics' cards draw (ADR-0216).
//! A stale share is its last value with its mark, a share that is missing a
//! dash, and a rate that is missing is left out, never "0" (ADR-0026);
//! a drive the layout has
//! no activity for - none of the three sensors - has no block. A sleeping
//! hard disk keeps its block as the drives' page keeps it: the share
//! missing, the rates left out, the hour up to the moment it fell asleep
//! (ADR-0166).
//!
//! Laid out so: a block's label in the capitals and its figure at the far
//! end on one baseline, the figure on a line of its own 2 px under the label
//! where the two do not fit; the bar 5 px under that line, 8 high; the
//! spare's line 4 px under the bar, the source 2 px under the spare; the
//! rates 4 px under the label's line, the hour 8 px under them; the two
//! blocks 14 px apart.

use egui::{Id, Painter, Rect, Ui, pos2, vec2};
use hwcockpit_ipc::DriveInfo;

use super::mono_ch;
use crate::charts::hour_chart::{self, Spec};
use crate::charts::hourchart::HourChart;
use crate::components::value_mark::ValueMark;
use crate::look::{Palette, SPACE, size};
use crate::pages::overview::figures::said;
use crate::pages::overview::processor::chart_height;
use crate::pages::storage::activity::Rates;
use crate::pages::storage::reckoning::{Activity, Shown, bounded, row_value_of, sources_of};
use crate::pages::storage::rows::{self, BLOCK_GAP, TRACK, TRACK_TOP};
use crate::pages::storage::temperature::colour;
use crate::processor::SPARK;
use crate::quality::last_of;
use crate::shell::State;
use crate::shell::text::{Face, Text, baseline_in, line_height, wrapped};
use crate::words::Words;

/// The gap between a block's label and its figure at the far end (10 px).
const LEAD_GAP: f32 = SPACE[4];

/// The gap between the bar and the spare's line, and between the label's
/// line and the rates (4 px).
const UNDER: f32 = SPACE[1];

/// The gap over the hour (8 px).
const CHART_GAP: f32 = SPACE[3];

/// The gap between the two blocks (14 px).
const BETWEEN: f32 = SPACE[6];

/// What a drive has left of its life, where it keeps a life counter
/// (`Life`).
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Life {
    /// The share of its rated life it has left, in per cent.
    pub(crate) left: f64,
    /// Its spare blocks, in per cent, where it keeps them, and the
    /// threshold it names for them.
    pub(crate) spare: Option<f64>,
    pub(crate) spare_limit: Option<f64>,
    /// Where the life comes from, where a maker's profile read it
    /// (ADR-0162).
    pub(crate) source: Option<String>,
}

/// A drive's life, by the drives' page's rule (`health.rs`): none where the
/// drive did not answer, nor where it keeps no life counter. `left` and
/// `spare` are the frame's readings of its `load/life` and `load/spare`.
pub(crate) fn life_of(
    drive: &DriveInfo,
    left: Option<f64>,
    spare: Option<f64>,
    words: &dyn Words,
) -> Option<Life> {
    if drive.why.is_some() {
        return None;
    }
    let left = left?;
    Some(Life {
        left: bounded(left),
        spare,
        spare_limit: row_value_of(&drive.attributes, "available-spare-threshold"),
        source: sources_of(
            drive.profile.as_ref(),
            Shown {
                life: true,
                written: false,
                read: false,
            },
            words,
        )
        .life,
    })
}

/// How far a line reaches over its baseline and under it.
#[derive(Debug, Clone, Copy, Default)]
struct Reach {
    above: f32,
    below: f32,
}

impl Reach {
    /// A line of one face and size in its own line box.
    fn of(face: Face, type_size: f32) -> Self {
        let line = line_height(type_size);
        let above = baseline_in(face, type_size, line);
        Self {
            above,
            below: line - above,
        }
    }

    fn max(self, other: Self) -> Self {
        Self {
            above: self.above.max(other.above),
            below: self.below.max(other.below),
        }
    }

    fn height(self) -> f32 {
        self.above + self.below
    }
}

/// A block's first line, laid out: its label in the capitals, and at the
/// far end its figure, the word after it and the mark of a stale value.
struct Lead {
    label: Text,
    figure: Text,
    word: Option<Text>,
    mark: Option<ValueMark>,
    reach: Reach,
}

impl Lead {
    fn new(
        painter: &Painter,
        label: &str,
        figure: &str,
        word: Option<&str>,
        mark: Option<ValueMark>,
        palette: &Palette,
    ) -> Self {
        let label = rows::caps(painter, label, palette);
        let figure = Text::new(painter, figure, Face::Mono, size::TEXT, 0.0, palette.ink);
        let word = word.map(|word| {
            Text::new(
                painter,
                word,
                Face::Body,
                size::SMALL,
                0.0,
                palette.ink_faint,
            )
        });
        let mut reach =
            Reach::of(Face::Semibold, size::CAPS).max(Reach::of(Face::Mono, size::TEXT));
        if word.is_some() {
            reach = reach.max(Reach::of(Face::Body, size::SMALL));
        }
        if let Some(mark) = &mark {
            reach = reach.max(Reach {
                above: mark.baseline(),
                below: mark.height() - mark.baseline(),
            });
        }
        Self {
            label,
            figure,
            word,
            mark,
            reach,
        }
    }

    /// The width of what stands at the far end: the figure, and after it the
    /// word and the mark, each behind the mono blank.
    fn reading_width(&self) -> f32 {
        let blank = mono_ch(size::TEXT);
        self.figure.width()
            + self.word.as_ref().map_or(0.0, |word| blank + word.width())
            + self.mark.as_ref().map_or(0.0, |mark| blank + mark.width())
    }

    /// Whether the label and the figure share one line at `width`.
    fn one_line(&self, width: f32) -> bool {
        self.label.width() + LEAD_GAP + self.reading_width() <= width + 0.01
    }

    fn height(&self, width: f32) -> f32 {
        if self.one_line(width) {
            self.reach.height()
        } else {
            2.0 * self.reach.height() + BLOCK_GAP
        }
    }

    /// Draws it from `x` and `top`, `width` wide; says how tall it came out.
    #[expect(
        clippy::too_many_arguments,
        reason = "the line, its place and the frame's state"
    )]
    fn show(
        &self,
        ui: &Ui,
        id: Id,
        x: f32,
        top: f32,
        width: f32,
        palette: &Palette,
        state: &mut State,
    ) -> f32 {
        let painter = ui.painter();
        let baseline = top + self.reach.above;
        self.label.paint_on_baseline(painter, x, baseline);
        let (line, mut at) = if self.one_line(width) {
            (baseline, x + width - self.reading_width())
        } else {
            (baseline + self.reach.height() + BLOCK_GAP, x)
        };
        self.figure.paint_on_baseline(painter, at, line);
        at += self.figure.width();
        let blank = mono_ch(size::TEXT);
        if let Some(word) = &self.word {
            at += blank;
            word.paint_on_baseline(painter, at, line);
            at += word.width();
        }
        if let Some(mark) = &self.mark {
            at += blank;
            mark.show(
                ui,
                id.with("mark"),
                pos2(at, line - mark.baseline()),
                palette,
                state,
            );
        }
        self.height(width)
    }
}

/// The block of the drive's life, laid out.
struct LifeBlock {
    lead: Lead,
    left: f64,
    /// The spare blocks with the drive's threshold, in words.
    spare: Option<String>,
    source: Option<String>,
}

impl LifeBlock {
    fn new(painter: &Painter, life: &Life, palette: &Palette, words: &dyn Words) -> Self {
        Self {
            lead: Lead::new(
                painter,
                words.drive_life(),
                &words.drive_used_percent(life.left),
                Some(words.drive_life_left()),
                None,
                palette,
            ),
            left: life.left,
            spare: life
                .spare
                .map(|spare| words.drive_spare_said(spare, life.spare_limit)),
            source: life.source.clone(),
        }
    }

    /// The spare's line broken into the lines of the column: `size::SMALL`
    /// in `ink_dim`, as the rows of the parts beside the ring.
    fn spare_lines(&self, painter: &Painter, width: f32, palette: &Palette) -> Vec<Text> {
        self.spare.as_deref().map_or_else(Vec::new, |spare| {
            wrapped(
                painter,
                spare,
                Face::Body,
                size::SMALL,
                palette.ink_dim,
                width,
                0.0,
            )
        })
    }

    /// The source's note broken into the lines of the column.
    fn source_lines(&self, painter: &Painter, width: f32, palette: &Palette) -> Vec<Text> {
        self.source.as_deref().map_or_else(Vec::new, |source| {
            rows::notes(painter, source, width, palette)
        })
    }

    fn height(&self, painter: &Painter, width: f32, palette: &Palette) -> f32 {
        let mut height = self.lead.height(width) + TRACK_TOP + TRACK;
        if self.spare.is_some() {
            #[expect(clippy::cast_precision_loss, reason = "a line or two")]
            let lines = self.spare_lines(painter, width, palette).len() as f32;
            height += UNDER + lines * line_height(size::SMALL);
        }
        if self.source.is_some() {
            #[expect(clippy::cast_precision_loss, reason = "a line or two")]
            let lines = self.source_lines(painter, width, palette).len() as f32;
            height += BLOCK_GAP + lines * line_height(size::NOTE);
        }
        height
    }

    /// Draws it from `x` and `top`, `width` wide; says how tall it came out.
    #[expect(
        clippy::too_many_arguments,
        reason = "the block, its place and the frame's state"
    )]
    fn show(
        &self,
        ui: &Ui,
        id: Id,
        x: f32,
        top: f32,
        width: f32,
        palette: &Palette,
        state: &mut State,
    ) -> f32 {
        let mut y = top + self.lead.show(ui, id, x, top, width, palette, state);
        y += TRACK_TOP;
        rows::track(
            ui,
            x,
            y,
            width,
            self.left,
            palette.series[0],
            palette.line,
            None,
            palette,
        );
        y += TRACK;
        let painter = ui.painter();
        if self.spare.is_some() {
            y += UNDER;
            let lines = self.spare_lines(painter, width, palette);
            y += rows::paint_lines(painter, &lines, x, y, line_height(size::SMALL));
        }
        if self.source.is_some() {
            y += BLOCK_GAP;
            let lines = self.source_lines(painter, width, palette);
            y += rows::paint_lines(painter, &lines, x, y, line_height(size::NOTE));
        }
        y - top
    }
}

/// The block of what the drive is doing, laid out.
struct ActivityBlock<'a> {
    lead: Lead,
    rates: Option<Rates>,
    chart: &'a HourChart,
}

impl<'a> ActivityBlock<'a> {
    fn new(
        painter: &Painter,
        activity: &'a Activity,
        now: u64,
        palette: &Palette,
        words: &dyn Words,
    ) -> Self {
        let quality = activity.quality.as_ref();
        // A stale share is its last value with its mark; a missing one the
        // bare dash, and no word after it. The reason stands behind the
        // temperature's dash of the same drive and on the drives' page: a
        // second dash with a sentence on the card would be a second button
        // named "–", which a screen reader could not tell from the first
        // (`testing/sweeps/accessibility.rs`, "identical-names").
        let shown = activity.busy.or_else(|| last_of(quality));
        let mark = ValueMark::new(
            painter,
            activity.busy,
            quality,
            false,
            now,
            true,
            palette,
            words,
        );
        Self {
            lead: Lead::new(
                painter,
                words.drive_activity(),
                &said(shown, "load", words),
                shown.map(|_| words.drive_busy()),
                mark,
                palette,
            ),
            rates: Rates::new(painter, activity, palette, words),
            chart: &activity.chart,
        }
    }

    fn height(&self, width: f32) -> f32 {
        let mut height = self.lead.height(width);
        if let Some(rates) = &self.rates {
            height += UNDER + rates.height(width);
        }
        if !self.chart.runs.is_empty() {
            height += CHART_GAP + chart_height(self.chart);
        }
        height
    }

    /// Draws it from `x` and `top`, `width` wide.
    #[expect(
        clippy::too_many_arguments,
        reason = "the block, its place and the frame's state"
    )]
    fn show(
        &self,
        ui: &Ui,
        id: Id,
        x: f32,
        top: f32,
        width: f32,
        palette: &Palette,
        state: &mut State,
        words: &dyn Words,
    ) {
        let mut y = top + self.lead.show(ui, id, x, top, width, palette, state);
        if let Some(rates) = &self.rates {
            y += UNDER;
            rates.paint(ui.painter(), x, y, width);
            y += rates.height(width);
        }
        if !self.chart.runs.is_empty() {
            y += CHART_GAP;
            let say = |value: f64| said(Some(value), "load", words);
            hour_chart::show(
                ui,
                Rect::from_min_size(pos2(x, y), vec2(width, hour_chart::HEIGHT)),
                &Spec {
                    id: id.with("hour"),
                    chart: self.chart,
                    frame: SPARK,
                    colour: colour(palette),
                    moments: &[],
                    say: &say,
                },
                palette,
                &mut state.focus,
                words,
            );
        }
    }
}

/// The second column, laid out: the life, the activity, or both.
pub(crate) struct Column<'a> {
    life: Option<LifeBlock>,
    activity: Option<ActivityBlock<'a>>,
}

impl<'a> Column<'a> {
    /// The column of a drive with this life and this activity; none where
    /// it has neither.
    pub(crate) fn new(
        painter: &Painter,
        (life, activity): (Option<&Life>, Option<&'a Activity>),
        now: u64,
        palette: &Palette,
        words: &dyn Words,
    ) -> Option<Self> {
        if life.is_none() && activity.is_none() {
            return None;
        }
        Some(Self {
            life: life.map(|life| LifeBlock::new(painter, life, palette, words)),
            activity: activity
                .map(|activity| ActivityBlock::new(painter, activity, now, palette, words)),
        })
    }

    /// How tall it comes out at `width`.
    pub(crate) fn height(&self, painter: &Painter, width: f32, palette: &Palette) -> f32 {
        let life = self
            .life
            .as_ref()
            .map(|block| block.height(painter, width, palette));
        let activity = self.activity.as_ref().map(|block| block.height(width));
        match (life, activity) {
            (Some(life), Some(activity)) => life + BETWEEN + activity,
            (life, activity) => life.or(activity).unwrap_or(0.0),
        }
    }

    /// Draws it from `x` and `top`, `width` wide.
    #[expect(
        clippy::too_many_arguments,
        reason = "the column, its place and the frame's state"
    )]
    pub(crate) fn show(
        &self,
        ui: &Ui,
        id: Id,
        x: f32,
        top: f32,
        width: f32,
        palette: &Palette,
        state: &mut State,
        words: &dyn Words,
    ) {
        let mut y = top;
        if let Some(life) = &self.life {
            y += life.show(ui, id.with("life"), x, y, width, palette, state);
            y += BETWEEN;
        }
        if let Some(activity) = &self.activity {
            activity.show(ui, id.with("activity"), x, y, width, palette, state, words);
        }
    }
}
