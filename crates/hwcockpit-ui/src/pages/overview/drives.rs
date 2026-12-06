// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A drive's card (F-034, ADR-0033), with what it is handed worked out.
//!
//! One card per drive. Its head names the model - a link to the drives'
//! page - with what to make of its health as a badge (`drives.rs`) and, at
//! the far end, the beat of the readings that verdict rests on, or that a
//! hard disk sleeps and since when (ADR-0166). Its body is how full it is
//! where the service names its letters (ADR-0149, `space.rs`): the ring of
//! the whole drive with the share in use in its middle, and the rows that
//! name its parts beside it from 360 px inside the card, under it below;
//! the temperature under the rows. A drive the service names no letter for
//! has the temperature alone. A drive without a medium - a card reader with
//! no card in it - has no card here at all, and gets one as soon as the
//! service sees a medium in it; the drives' page keeps listing it with
//! "kein Medium" (asked for on 2026-11-21).
//!
//! **The temperature** is said where the layout places the drive's sensor
//! at all, and left out where it places none - a USB stick -, so that "–"
//! says a reading missing now and nothing else (ADR-0026, as
//! `pages/storage/reckoning.rs` reads `has`). Where the drive names a
//! warning threshold (`DriveInfo.warning`), the threshold stands after the
//! figure - "37,0 °C · warnt ab 85 °C" - and a thin bar under the line runs
//! from nought to that threshold, its end marked, filled as far as the
//! reading where there is a valid one (`THIN`); without a threshold the
//! figure stands alone.
//!
//! **The second column** (asked for on 2026-11-21, `drives/column.rs`): the
//! drive's life and what it is doing, each where the drive has it. It
//! stands beside the ring and its rows from `SECOND_FROM` inside the card,
//! 24 px after the rows' longest line, and under them in a narrower card or
//! where there is no ring - as the rows go under the ring below 360 px. A
//! USB stick's card is the ring with its rows and the activity, nothing
//! else.
//!
//! A pair - a term and its figure on a baseline, the halves side by side
//! where they fit - is written here and drawn by the interfaces' card as
//! well ([`Pair`]), each half there with the swatch of its line in the
//! interface's hour before its term (asked for on 2026-11-22).

mod column;

use egui::{Color32, CornerRadius, Id, Painter, Pos2, Rect, Stroke, StrokeKind, Ui, pos2, vec2};
use hwcockpit_ipc::{DriveInfo, ValueQuality};

use self::column::{Column, Life, life_of};
use super::figures::said;
use super::head::{self, Head, Inline};
use super::{Cx, Overview, panel};
use crate::charts::ring_chart;
use crate::components::hint;
use crate::components::tag::Tag;
use crate::components::value_mark::ValueMark;
use crate::drives::{Health, Judgement, Verdict, judgement_of};
use crate::look::{self, Palette, size};
use crate::pages::storage::reckoning::{Activity, Sensors, activity_of};
use crate::quality::{figure_why, last_of};
use crate::shell::State;
use crate::shell::route::Page;
use crate::shell::snapped;
use crate::shell::text::{Face, Text, baseline_in, line_height};
use crate::space::{Space, Swatch, space_of};
use crate::words::Words;

/// The body's padding: 10 px above, 12 px beside and below.
const BODY_TOP: f32 = look::SPACE[4];
const BODY_SIDE: f32 = look::SPACE[5];
const BODY_BOTTOM: f32 = look::SPACE[5];

/// The gap between the blocks of the body (8 px).
const BODY_GAP: f32 = look::SPACE[3];

/// From this width inside the card the ring stands beside its rows.
const BESIDE_FROM: f32 = 360.0;

/// The rows beside the ring are no wider than this.
const ROWS_MOST: f32 = 320.0;

/// The gap between the rows of the parts (3 px).
const PARTS_GAP: f32 = 3.0;

/// The gap between a row's swatch, its name and its figure (7 px).
const ROW_GAP: f32 = 7.0;

/// The padding before a row's figure (10 px).
const FIGURE_PAD: f32 = look::SPACE[4];

/// A swatch's side and corner.
const SWATCH: f32 = 9.0;

/// From this width inside the card the second column stands beside the
/// ring and its rows (asked for on 2026-11-21): the ring's 156 px with its
/// padding, the rows' column of [`ROWS_MOST`] at the most, and 244 for the
/// second column - [`SECOND_LEAST`] and its padding. Measured in the
/// made-up machine: the overview's tiles are 482.5 px wide at 1240 by 760,
/// 662.5 at 1600 by 900 and 794 at 1850 by 1100; the card the request was
/// made from, about 740 px wide, has its second column beside the rows.
/// The interfaces' card puts its hours beside their lines from the same
/// width (`network.rs`, asked for on 2026-11-22), so that the tiles under
/// the hour change their form together.
pub(super) const SECOND_FROM: f32 = 720.0;

/// The least the second column's content is wide beside the rows: its
/// widest line that does not wrap - "AKTIVITÄT" with a stale share and its
/// mark - stays on one line and the hour keeps room for its drawing beside
/// its figures; the two rates go onto two lines where they do not fit on
/// one (`Rates`). An interface's hour keeps the same room.
pub(super) const SECOND_LEAST: f32 = 220.0;

/// The gap between the first column and the second under it (14 px).
pub(super) const SECOND_GAP: f32 = look::SPACE[6];

/// The temperature's thin bar: 4 px high, its end's mark 10 px high and
/// 2 px wide, 4 px under the line.
const THIN: f32 = 4.0;
const THIN_END: f32 = 10.0;
const THIN_ABOVE: f32 = look::SPACE[1];

/// One drive, as its card draws it (`Disk`).
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Disk {
    /// Its prefix, which the list is keyed by.
    pub(crate) key: String,
    /// Its model, at whatever length the firmware gives it.
    pub(crate) model: String,
    /// Whether the layout places its temperature sensor at all: the line is
    /// left out where it places none (ADR-0026).
    pub(crate) warm: bool,
    /// Its temperature this cycle, where it reported one.
    pub(crate) temperature: Option<f64>,
    /// What the frame says of that temperature where it is not valid.
    pub(crate) quality: Option<ValueQuality>,
    /// The warning threshold it names for its temperature, in degrees
    /// Celsius.
    pub(crate) warning: Option<f64>,
    /// What it has left of its life, where it keeps a life counter.
    pub(crate) life: Option<Life>,
    /// What it is doing, where the layout has its activity (ADR-0216).
    pub(crate) activity: Option<Activity>,
    /// What to make of its health, where it said enough to be judged.
    pub(crate) judged: Option<Verdict>,
    /// Why it is called that, as the badge's tip.
    pub(crate) judged_why: Option<String>,
    /// The quiet remark at the far end of the head, and the sentence behind
    /// it: the beat of the health readings, or that it sleeps.
    pub(crate) remark: Option<String>,
    pub(crate) remark_why: Option<String>,
    /// How full it is, where the service names its letters.
    pub(crate) space: Option<Space>,
}

/// What the frame read of one drive (`Read`).
#[derive(Debug, Clone, Default)]
struct Read {
    /// Its life, spare and errors, which its verdict rests on.
    health: Health,
    /// Whether the layout places its temperature sensor at all.
    warm: bool,
    temperature: Option<f64>,
    quality: Option<ValueQuality>,
    /// What it is doing, where the layout has its activity.
    activity: Option<Activity>,
}

/// The drives as the card draws them: the model names from the
/// answer to `storage.list`, the readings from the frame and the hour of
/// its activity from the record; `now` is the frame's moment, which
/// decides only whether "schläft seit" names the day.
pub(crate) fn disks_of(
    found: &[DriveInfo],
    cx: &Cx<'_>,
    now: u64,
    palette: &Palette,
    words: &dyn Words,
) -> Vec<Disk> {
    let span = cx.small_span();
    let hour = |id: &str| cx.model.record.readings(id).spanned(span);
    found
        .iter()
        .map(|drive| {
            let ids = Sensors::of(&drive.prefix);
            let read = |id: &str| cx.look.now(Some(id));
            disk_of(
                drive,
                Read {
                    health: Health {
                        life_left: read(&ids.life),
                        spare: read(&ids.spare),
                        errors: read(&ids.errors),
                    },
                    warm: cx.look.place(&ids.temperature).is_some(),
                    temperature: read(&ids.temperature),
                    quality: cx.look.quality(Some(&ids.temperature)).cloned(),
                    activity: activity_of(&drive.prefix, &cx.look, &hour, words),
                },
                now,
                palette,
                words,
            )
        })
        .collect()
}

/// One drive, from what the service said of it and what the frame read.
fn disk_of(drive: &DriveInfo, read: Read, now: u64, palette: &Palette, words: &dyn Words) -> Disk {
    let Read {
        health,
        warm,
        temperature,
        quality,
        activity,
    } = read;
    // The service's word for a hard disk where it sent one, this window's
    // own from the frame's life, spare and errors otherwise (`drives.rs`).
    let judgement: Option<Judgement> =
        judgement_of(drive.judged.as_ref(), &drive.attributes, health);
    let judged_why = judgement.as_ref().map(|judged| {
        if judged.disk {
            words.drive_disk_verdict_why(
                judged.verdict.code(),
                judged
                    .attribute
                    .as_ref()
                    .map(|(key, number)| (key.as_str(), *number)),
            )
        } else {
            words.drive_verdict_why(judged.verdict.code())
        }
    });
    // A sleeping hard disk says so, and since when, in the remark's place
    // (ADR-0166); otherwise the beat, hung on this drive's own verdict.
    let (remark, remark_why) = match (drive.asleep_since, &judgement) {
        (Some(since), _) => (
            Some(words.drive_asleep(since, now)),
            Some(words.drive_asleep_why().to_owned()),
        ),
        (None, Some(judged)) => (
            Some(words.drives_health_beat().to_owned()),
            Some(
                if judged.disk {
                    words.drives_health_beat_disk_why()
                } else {
                    words.drives_health_beat_why()
                }
                .to_owned(),
            ),
        ),
        (None, None) => (None, None),
    };
    Disk {
        key: drive.prefix.clone(),
        model: drive.model.clone(),
        warm,
        temperature,
        quality,
        warning: drive
            .warning
            .filter(|warning| warning.is_finite() && *warning > 0.0),
        life: life_of(drive, health.life_left, health.spare, words),
        activity,
        judged: judgement.map(|judged| judged.verdict),
        judged_why,
        remark,
        remark_why,
        space: space_of(drive, palette, words),
    }
}

/// Whether the overview draws a card for a drive: for every drive but one
/// with no medium in it - a card reader without a card, which has nothing
/// to show (asked for on 2026-11-21). Its card comes as soon as the service
/// sees a medium in it; the drives' page lists it either way, with "kein
/// Medium". A drive that says neither - a fixed one - has its card.
fn carded(drive: &DriveInfo) -> bool {
    drive.medium != Some(false)
}

/// How many drive cards there are: one per drive the service described,
/// but for those without a medium.
pub(crate) fn count(cx: &Cx<'_>) -> usize {
    cx.drives.iter().filter(|drive| carded(drive)).count()
}

/// The `index`th drive with a card, worked out for this frame.
fn disk(index: usize, cx: &Cx<'_>, words: &dyn Words) -> Option<Disk> {
    let drive = cx.drives.iter().filter(|drive| carded(drive)).nth(index)?;
    // The service's clock, as on the drives' page, and this machine's only
    // before the first frame.
    let now = cx.model.last_frame_at.unwrap_or(cx.now);
    disks_of(std::slice::from_ref(drive), cx, now, &cx.palette, words)
        .into_iter()
        .next()
}

/// The verdict's colour, as the drives' page gives it.
pub(crate) fn tone(verdict: Verdict, palette: &Palette) -> Color32 {
    match verdict {
        Verdict::Watch => palette.warn,
        Verdict::Serious => palette.bad,
        Verdict::Healthy => palette.good,
    }
}

/// The verdict as the head's badge.
fn verdict_tag(
    painter: &Painter,
    disk: &Disk,
    palette: &Palette,
    words: &dyn Words,
) -> Option<Tag> {
    let verdict = disk.judged?;
    let tone = tone(verdict, palette);
    Some(Tag::new(
        painter,
        &words.drive_verdict(verdict.code()),
        tone,
        look::mix_oklab(tone, 0.55, palette.line),
    ))
}

/// One half of a pair: a term, its figure, and what stands behind it.
pub(crate) struct Half {
    pub(crate) term: Text,
    pub(crate) value: Text,
    /// How wide the figure is held at the least.
    pub(crate) room: f32,
    /// The sentence a missing figure's dash carries.
    pub(crate) why: Option<String>,
    /// The mark of a stale figure, after it.
    pub(crate) mark: Option<ValueMark>,
    /// What stands after the figure and its mark, in the term's type: a
    /// drive's warning threshold after its temperature.
    pub(crate) after: Option<Text>,
    /// The swatch of the line it has in a chart, before the term: an
    /// interface's rates over the hour of both directions (asked for on
    /// 2026-11-22).
    pub(crate) swatch: Option<usize>,
}

/// The gap between a half's swatch and its term (7 px, as a reading's label
/// of the network page has it).
const SWATCH_GAP: f32 = 7.0;

/// The term's and the figure's line boxes: `size::SMALL` and `size::TEXT`.
fn pair_lines() -> (f32, f32) {
    (line_height(size::SMALL), line_height(size::TEXT))
}

impl Half {
    /// A term at `size::SMALL` in `ink_faint`, its figure in the mono face
    /// at `size::TEXT` in `ink_dim`.
    pub(crate) fn new(painter: &Painter, term: &str, value: &str, palette: &Palette) -> Self {
        Self {
            term: Text::new(
                painter,
                term,
                Face::Body,
                size::SMALL,
                0.0,
                palette.ink_faint,
            ),
            value: Text::new(painter, value, Face::Mono, size::TEXT, 0.0, palette.ink_dim),
            room: 0.0,
            why: None,
            mark: None,
            after: None,
            swatch: None,
        }
    }

    /// The room its swatch takes before the term, its gap included.
    fn lead(&self) -> f32 {
        self.swatch
            .map_or(0.0, |_| crate::charts::swatch::WIDE + SWATCH_GAP)
    }

    /// The blank between the figure and its mark, in the mono face.
    fn blank(&self) -> f32 {
        if self.mark.is_some() {
            mono_ch(size::TEXT)
        } else {
            0.0
        }
    }

    /// What stands after the figure and its mark, behind the mono blank.
    fn after_width(&self) -> f32 {
        self.after
            .as_ref()
            .map_or(0.0, |after| mono_ch(size::TEXT) + after.width())
    }

    fn figure_width(&self) -> f32 {
        (self.value.width()
            + self.blank()
            + self.mark.as_ref().map_or(0.0, ValueMark::width)
            + self.after_width())
        .max(self.room)
    }

    /// How wide it is in its row: the swatch, the term, 6 px, the figure.
    fn width(&self) -> f32 {
        self.lead() + self.term.width() + look::SPACE[2] + self.figure_width()
    }

    /// How far it reaches over its baseline and under it.
    fn extent(&self) -> (f32, f32) {
        let (small, text) = pair_lines();
        let mut above = baseline_in(Face::Body, size::SMALL, small).max(baseline_in(
            Face::Mono,
            size::TEXT,
            text,
        ));
        let mut below = (small - baseline_in(Face::Body, size::SMALL, small))
            .max(text - baseline_in(Face::Mono, size::TEXT, text));
        if let Some(mark) = &self.mark {
            above = above.max(mark.baseline());
            below = below.max(mark.height() - mark.baseline());
        }
        (above, below)
    }
}

/// The width of a figure of the mono face: Cascadia Mono's advance,
/// 1200 of 2048 units.
pub(crate) fn mono_ch(type_size: f32) -> f32 {
    type_size * 1200.0 / 2048.0
}

/// A pair: halves side by side, 18 px apart, wrapping onto a row of
/// their own 2 px below where the width is too little for both.
pub(crate) struct Pair {
    pub(crate) halves: Vec<Half>,
}

impl Pair {
    /// The rows the halves stand in at `width`: each its halves' indices,
    /// its height and its baseline.
    fn rows(&self, width: f32) -> Vec<(Vec<usize>, f32, f32)> {
        let mut rows: Vec<(Vec<usize>, f32, f32)> = Vec::new();
        let mut used = 0.0;
        for (index, half) in self.halves.iter().enumerate() {
            let (above, below) = half.extent();
            let fits = rows
                .last()
                .is_some_and(|_| used + 18.0 + half.width() <= width + 0.01);
            if fits && let Some((members, height, baseline)) = rows.last_mut() {
                members.push(index);
                let below_now = (*height - *baseline).max(below);
                *baseline = baseline.max(above);
                *height = *baseline + below_now;
                used += 18.0 + half.width();
            } else {
                rows.push((vec![index], above + below, above));
                used = half.width();
            }
        }
        rows
    }

    /// How wide it is with every half on one row.
    pub(crate) fn width(&self) -> f32 {
        #[expect(clippy::cast_precision_loss, reason = "a half or two")]
        let gaps = self.halves.len().saturating_sub(1) as f32 * 18.0;
        self.halves.iter().map(Half::width).sum::<f32>() + gaps
    }

    /// How tall it is at `width`.
    pub(crate) fn height(&self, width: f32) -> f32 {
        let rows = self.rows(width);
        #[expect(clippy::cast_precision_loss, reason = "a row or two")]
        let gaps = rows.len().saturating_sub(1) as f32 * look::SPACE[0];
        rows.iter().map(|(_, height, _)| height).sum::<f32>() + gaps
    }

    /// Draws it from `at`, no wider than `width`; says how tall it came out.
    pub(crate) fn show(
        &self,
        ui: &Ui,
        id: Id,
        at: Pos2,
        width: f32,
        palette: &Palette,
        state: &mut State,
    ) -> f32 {
        let (_, text) = pair_lines();
        let mut y = at.y;
        for (row, (members, height, baseline)) in self.rows(width).iter().enumerate() {
            if row > 0 {
                y += look::SPACE[0];
            }
            let mut x = at.x;
            for index in members {
                let Some(half) = self.halves.get(*index) else {
                    continue;
                };
                let line = y + baseline;
                if let Some(slot) = half.swatch {
                    // In the middle of the term's line box.
                    let (small, _) = pair_lines();
                    let middle = line - baseline_in(Face::Body, size::SMALL, small) + small / 2.0;
                    crate::charts::swatch::paint(
                        ui.painter(),
                        pos2(x, middle - crate::charts::swatch::HIGH / 2.0),
                        slot,
                        false,
                        palette,
                    );
                }
                let term_x = x + half.lead();
                half.term.paint_on_baseline(ui.painter(), term_x, line);
                let value_x = term_x + half.term.width() + look::SPACE[2];
                hint::show(
                    ui,
                    id.with(*index),
                    &half.value,
                    value_x,
                    line,
                    text,
                    half.why.as_deref(),
                    palette,
                    state,
                );
                let mark_x = value_x + half.value.width() + half.blank();
                if let Some(mark) = &half.mark {
                    mark.show(
                        ui,
                        id.with((*index, "mark")),
                        pos2(mark_x, line - mark.baseline()),
                        palette,
                        state,
                    );
                }
                if let Some(after) = &half.after {
                    let after_x = mark_x
                        + half.mark.as_ref().map_or(0.0, ValueMark::width)
                        + mono_ch(size::TEXT);
                    after.paint_on_baseline(ui.painter(), after_x, line);
                }
                x += half.width() + 18.0;
            }
            y += height;
        }
        y - at.y
    }
}

/// The temperature's line, laid out, and the thin bar under it (`Warmth`).
struct Warmth {
    line: Pair,
    /// The reading and the warning threshold the bar is drawn from: where
    /// the drive names a threshold and the reading is valid.
    bar: Option<(f64, f64)>,
}

/// The temperature, as small as it was on the day the card was cut out,
/// with the drive's warning threshold after it where it names one; nothing
/// where the layout has no temperature sensor for the drive (`warmth`).
fn warmth(
    painter: &Painter,
    disk: &Disk,
    now: u64,
    palette: &Palette,
    words: &dyn Words,
) -> Option<Warmth> {
    if !disk.warm {
        return None;
    }
    let shown = disk.temperature.or_else(|| last_of(disk.quality.as_ref()));
    let mut half = Half::new(
        painter,
        words.drive_temperature(),
        &said(shown, "temperature", words),
        palette,
    );
    half.why = figure_why(None, disk.quality.as_ref(), now, words);
    half.mark = ValueMark::new(
        painter,
        disk.temperature,
        disk.quality.as_ref(),
        false,
        now,
        true,
        palette,
        words,
    );
    half.after = disk.warning.map(|warning| {
        Text::new(
            painter,
            &format!("· {}", words.drive_warns_from(warning)),
            Face::Body,
            size::SMALL,
            0.0,
            palette.ink_faint,
        )
    });
    Some(Warmth {
        line: Pair { halves: vec![half] },
        // As the drives' page draws its bar: against a threshold the drive
        // named and for a valid reading, never for a stale one.
        bar: disk.temperature.zip(disk.warning),
    })
}

impl Warmth {
    /// How tall it comes out at `width`: the line, and the bar under it.
    fn height(&self, width: f32) -> f32 {
        self.line.height(width) + self.bar.map_or(0.0, |_| THIN_ABOVE + THIN_END)
    }

    /// How wide the line is on one row.
    fn width(&self) -> f32 {
        self.line.width()
    }

    /// Draws it from `at`, the line no wider than `width` and the bar
    /// `bar_width` wide.
    fn show(
        &self,
        ui: &Ui,
        id: Id,
        at: Pos2,
        (width, bar_width): (f32, f32),
        palette: &Palette,
        state: &mut State,
    ) {
        let tall = self.line.show(ui, id, at, width, palette, state);
        if let Some(reading) = self.bar {
            threshold_bar(
                ui,
                pos2(at.x, at.y + tall + THIN_ABOVE),
                bar_width,
                reading,
                palette,
            );
        }
    }
}

/// The thin bar from nought to the drive's warning threshold: its track in
/// `line` - `Canvas` with an edge of `GrayText` in a contrast theme, as the
/// drives' page's bars -, filled in the temperature's colour of that page
/// as far as the reading stands, full past the threshold, and its end
/// marked by a stroke 2 px wide in `warn` - `Highlight` in a contrast
/// theme - 3 px over and under the track. Drawn from `at`, `width` wide.
fn threshold_bar(
    ui: &Ui,
    at: Pos2,
    width: f32,
    (temperature, warning): (f64, f64),
    palette: &Palette,
) {
    let painter = ui.painter();
    let round = CornerRadius::same(2);
    let track = snapped(
        ui,
        Rect::from_min_size(
            pos2(at.x, at.y + (THIN_END - THIN) / 2.0),
            vec2(width, THIN),
        ),
    );
    if palette.forced.is_some() {
        painter.rect_filled(track, round, palette.bg);
        look::track_edge(painter, track, 2.0, palette);
    } else {
        painter.rect_filled(track, round, palette.line);
    }
    #[expect(clippy::cast_possible_truncation, reason = "a share of a bar")]
    let share = (temperature / warning).clamp(0.0, 1.0) as f32;
    let filled = track.width() * share;
    let fill = palette.series[1];
    if filled > 0.0 {
        painter.rect_filled(
            Rect::from_min_size(track.min, vec2(filled, track.height())),
            round,
            fill,
        );
    }
    let end = snapped(
        ui,
        Rect::from_min_size(pos2(at.x + width - 2.0, at.y), vec2(2.0, THIN_END)),
    );
    painter.rect_filled(end, CornerRadius::same(1), palette.mark(palette.warn));
    // A pixel of `Canvas` round the mark where the fill under it is
    // `Highlight` too.
    if filled > track.width() - end.width()
        && palette
            .forced
            .is_some_and(|system| fill == system.highlight)
    {
        look::lifted(painter, end, palette);
    }
}

/// The ring's part of the card: its label over it, 4 px between, 10 px
/// above and 12 px beside. The drives' page draws the same dial without
/// the card's padding.
pub(crate) struct Dial {
    label: Text,
    label_line: f32,
    figure: Text,
    si: Text,
}

impl Dial {
    pub(crate) fn new(
        painter: &Painter,
        space: &Space,
        palette: &Palette,
        words: &dyn Words,
    ) -> Self {
        Self {
            label: Text::new(
                painter,
                &space.label.to_uppercase(),
                Face::Semibold,
                size::CAPS,
                0.08 * size::CAPS,
                palette.ink_faint,
            ),
            label_line: line_height(size::CAPS),
            figure: Text::new(
                painter,
                &words.reading(space.share, "load"),
                Face::Mono,
                size::BIG,
                0.0,
                palette.ink,
            ),
            si: Text::new(
                painter,
                &words.unit("load", space.share),
                Face::Body,
                size::SMALL,
                0.0,
                palette.ink_faint,
            ),
        }
    }

    /// Its width beside the rows: the ring or the label, and the padding.
    fn width(&self) -> f32 {
        self.bare_width() + 2.0 * BODY_SIDE
    }

    /// Its height, the padding under it where it stands beside the rows.
    fn height(&self, beside: bool) -> f32 {
        BODY_TOP + self.bare_height() + if beside { BODY_BOTTOM } else { 0.0 }
    }

    /// Draws it in `rect`: the label at the left, the ring and its figure
    /// in the middle, the figure over the ring.
    fn paint(&self, painter: &Painter, rect: Rect, space: &Space, palette: &Palette) {
        self.paint_bare(
            painter,
            pos2(rect.min.x + BODY_SIDE, rect.min.y + BODY_TOP),
            rect.width() - 2.0 * BODY_SIDE,
            space,
            palette,
        );
    }

    /// Its width without the card's padding: the ring or the label.
    pub(crate) fn bare_width(&self) -> f32 {
        self.label.width().max(ring_chart::SIZE)
    }

    /// Its height without the card's padding: the label, 4 px, the
    /// ring.
    pub(crate) fn bare_height(&self) -> f32 {
        self.label_line + look::SPACE[1] + ring_chart::SIZE
    }

    /// Draws it from `at`, `inner` wide, without the card's padding.
    pub(crate) fn paint_bare(
        &self,
        painter: &Painter,
        at: Pos2,
        inner: f32,
        space: &Space,
        palette: &Palette,
    ) {
        let left = at.x;
        let mut y = at.y;
        self.label
            .paint_in_line(painter, pos2(left, y), self.label_line);
        y += self.label_line + look::SPACE[1];
        let ring_left = left + (inner - ring_chart::SIZE) / 2.0;
        let centre = pos2(
            ring_left + ring_chart::SIZE / 2.0,
            y + ring_chart::SIZE / 2.0,
        );
        ring_chart::paint(painter, centre, ring_chart::SIZE, &space.ring, palette);
        // The share's line, 1.05 times the big figure's size, in the
        // middle of the ring; the unit after it on its baseline, behind the
        // blank between the two spans - in the figure's mono face - and its
        // 2 px of margin.
        let line = (size::BIG * 1.05 * 64.0).floor() / 64.0;
        let gap = mono_ch(size::BIG) + look::SPACE[1];
        let width = self.figure.width() + gap + self.si.width();
        let top = centre.y - line / 2.0;
        let baseline = top + self.figure.baseline_in(line);
        let x = centre.x - width / 2.0;
        self.figure.paint_on_baseline(painter, x, baseline);
        self.si
            .paint_on_baseline(painter, x + self.figure.width() + gap, baseline);
    }
}

/// One row of the parts, laid out.
struct PartRow {
    name: Text,
    figure: Text,
    tone: Option<Color32>,
    mark: Option<Swatch>,
    /// The drive's whole, under a line of its own.
    whole: bool,
}

/// The rows that name the parts, laid out; the drives' page
/// draws the same rows.
pub(crate) struct Parts {
    rows: Vec<PartRow>,
    /// Whether a swatch's room is kept: only beside a ring.
    swatched: bool,
}

impl Parts {
    pub(crate) fn new(painter: &Painter, space: &Space, palette: &Palette) -> Self {
        Self {
            rows: space
                .rows
                .iter()
                .map(|row| PartRow {
                    name: Text::new(
                        painter,
                        &row.name,
                        Face::Body,
                        size::SMALL,
                        0.0,
                        palette.ink_dim,
                    ),
                    figure: Text::new(
                        painter,
                        &row.figure,
                        Face::Mono,
                        size::SMALL,
                        0.0,
                        palette.ink,
                    ),
                    tone: row
                        .tone
                        .map(|tone| crate::charts::ring::swatch_tone(tone, row.standing, palette)),
                    mark: row.mark,
                    whole: row.key == "total",
                })
                .collect(),
            swatched: !space.ring.is_empty(),
        }
    }

    /// Its width as wide as its longest row, no wider than `most`.
    pub(crate) fn width(&self, most: f32) -> f32 {
        let swatch = if self.swatched { SWATCH + ROW_GAP } else { 0.0 };
        self.rows
            .iter()
            .map(|row| swatch + row.name.width() + ROW_GAP + FIGURE_PAD + row.figure.width())
            .fold(0.0, f32::max)
            .min(most)
    }

    pub(crate) fn height(&self) -> f32 {
        let line = line_height(size::SMALL);
        self.rows
            .iter()
            .enumerate()
            .map(|(index, row)| {
                let gap = if index == 0 { 0.0 } else { PARTS_GAP };
                // The whole's row: a pixel's margin, 4 px and a line
                // above it.
                let rule = if row.whole {
                    1.0 + look::SPACE[1] + 1.0
                } else {
                    0.0
                };
                gap + rule + line
            })
            .sum()
    }

    /// Draws it from `at`, `width` wide; says how tall it came out.
    pub(crate) fn paint(&self, ui: &Ui, at: Pos2, width: f32, palette: &Palette) -> f32 {
        let painter = ui.painter();
        let line = line_height(size::SMALL);
        let mut y = at.y;
        for (index, row) in self.rows.iter().enumerate() {
            let PartRow {
                name,
                figure,
                tone,
                mark,
                whole,
            } = row;
            if index > 0 {
                y += PARTS_GAP;
            }
            if *whole {
                y += 1.0;
                let rule = Rect::from_min_size(pos2(at.x, y), vec2(width, 1.0));
                painter.rect_filled(snapped(ui, rule), CornerRadius::ZERO, palette.line_soft);
                y += 1.0 + look::SPACE[1];
            }
            let mut x = at.x;
            if self.swatched {
                let middle = y + line / 2.0;
                if let Some(tone) = tone {
                    let (height, corner) = if *mark == Some(Swatch::Rest) {
                        (3.0, 1)
                    } else {
                        (SWATCH, 2)
                    };
                    let swatch = snapped(
                        ui,
                        Rect::from_min_size(pos2(x, middle - height / 2.0), vec2(SWATCH, height)),
                    );
                    painter.rect_filled(swatch, CornerRadius::same(corner), *tone);
                    if *mark == Some(Swatch::Free) {
                        painter.rect_stroke(
                            swatch,
                            CornerRadius::same(corner),
                            Stroke::new(1.0, crate::charts::ring::hairline(palette)),
                            StrokeKind::Outside,
                        );
                    }
                }
                x += SWATCH + ROW_GAP;
            }
            let baseline = y + name.baseline_in(line);
            let room = at.x + width - figure.width() - FIGURE_PAD - ROW_GAP - x;
            if name.width() > room {
                // Cut short where the list is narrower than its longest
                // name, with an ellipsis.
                let clipped = crate::components::clipped::Clipped::new(
                    painter,
                    name.text(),
                    Face::Body,
                    size::SMALL,
                    0.0,
                    palette.ink_dim,
                    room.max(0.0),
                );
                clipped.text.paint_on_baseline(painter, x, baseline);
            } else {
                name.paint_on_baseline(painter, x, baseline);
            }
            figure.paint_on_baseline(painter, at.x + width - figure.width(), baseline);
            y += line;
        }
        y - at.y
    }
}

/// The card laid out at a width, before anything is drawn: its head, and
/// under it the first column and the second.
struct Laid<'a> {
    head: f32,
    body: Columns<'a>,
    height: f32,
}

/// What the first column holds.
enum First {
    /// Nothing: no letter the service names, and no temperature sensor.
    Nothing,
    /// The temperature alone.
    Warmth(Warmth),
    /// The ring and the rows, beside one another or the ring over them,
    /// and under the rows the temperature, where the drive has a sensor.
    Space {
        dial: Option<Dial>,
        parts: Parts,
        warmth: Option<Warmth>,
        beside: bool,
    },
}

/// The ring's width and the rows' column's inside the card's frame, `inner`
/// wide: side by side, the rows' column no wider than [`ROWS_MOST`]; the
/// ring over the rows otherwise, each across the card.
fn space_widths(dial: Option<&Dial>, beside: bool, inner: f32) -> (f32, f32) {
    if beside {
        let dial_width = dial.map_or(0.0, Dial::width);
        (dial_width, (inner - dial_width).min(ROWS_MOST))
    } else {
        (inner, inner)
    }
}

/// How wide the rows and the temperature under them are drawn in a column
/// whose content is `rows_width` wide: as wide as their longest line, which
/// the temperature's bar takes as well.
fn rows_used(parts: &Parts, warmth: Option<&Warmth>, rows_width: f32) -> f32 {
    parts
        .width(rows_width)
        .max(warmth.map_or(0.0, Warmth::width))
        .min(rows_width)
}

/// How tall the rows' column comes out, its padding included.
fn column_height(parts: &Parts, warmth: Option<&Warmth>, rows_width: f32) -> f32 {
    BODY_TOP
        + parts.height()
        + warmth.map_or(0.0, |warmth| BODY_GAP + warmth.height(rows_width))
        + BODY_BOTTOM
}

impl First {
    fn of(
        painter: &Painter,
        inner: f32,
        disk: &Disk,
        now: u64,
        palette: &Palette,
        words: &dyn Words,
    ) -> Self {
        let warmth = warmth(painter, disk, now, palette, words);
        match &disk.space {
            Some(space) => {
                let ringed = !space.ring.is_empty();
                Self::Space {
                    dial: ringed.then(|| Dial::new(painter, space, palette, words)),
                    parts: Parts::new(painter, space, palette),
                    warmth,
                    beside: ringed && inner >= BESIDE_FROM,
                }
            }
            None => warmth.map_or(Self::Nothing, Self::Warmth),
        }
    }

    /// How tall it comes out inside a card's frame `inner` wide, its
    /// padding included; nothing for nothing.
    fn height(&self, inner: f32) -> f32 {
        match self {
            Self::Nothing => 0.0,
            Self::Warmth(warmth) => BODY_TOP + warmth.height(inner - 2.0 * BODY_SIDE) + BODY_BOTTOM,
            Self::Space {
                dial,
                parts,
                warmth,
                beside,
            } => {
                let (_, column_width) = space_widths(dial.as_ref(), *beside, inner);
                let column = column_height(parts, warmth.as_ref(), column_width - 2.0 * BODY_SIDE);
                let dial_height = dial.as_ref().map_or(0.0, |dial| dial.height(*beside));
                if *beside {
                    dial_height.max(column)
                } else {
                    dial_height + column
                }
            }
        }
    }

    /// Where a second column's content may begin beside it, from the card's
    /// frame: 24 px after the rows' longest line - where the ring stands
    /// beside its rows, and nowhere else.
    fn end(&self, inner: f32) -> Option<f32> {
        let Self::Space {
            dial,
            parts,
            warmth,
            beside: true,
        } = self
        else {
            return None;
        };
        let (dial_width, column_width) = space_widths(dial.as_ref(), true, inner);
        let used = rows_used(parts, warmth.as_ref(), column_width - 2.0 * BODY_SIDE);
        Some(dial_width + BODY_SIDE + used + 2.0 * BODY_SIDE)
    }

    /// Draws it under the head, from `top`, inside the card's frame.
    #[expect(
        clippy::too_many_arguments,
        reason = "its place, what it draws and the frame's state"
    )]
    fn show(
        &self,
        ui: &Ui,
        id: Id,
        inner: Rect,
        top: f32,
        space: Option<&Space>,
        palette: &Palette,
        state: &mut State,
    ) {
        match self {
            Self::Nothing => {}
            Self::Warmth(warmth) => {
                let width = inner.width() - 2.0 * BODY_SIDE;
                warmth.show(
                    ui,
                    id.with("warmth"),
                    pos2(inner.min.x + BODY_SIDE, top + BODY_TOP),
                    (width, warmth.width().min(width)),
                    palette,
                    state,
                );
            }
            Self::Space {
                dial,
                parts,
                warmth,
                beside,
            } => {
                if let Some(space) = space {
                    let laid = SpaceBody {
                        dial: dial.as_ref(),
                        parts,
                        warmth: warmth.as_ref(),
                        beside: *beside,
                    };
                    laid.show(ui, id, inner, top, space, palette, state);
                }
            }
        }
    }
}

/// The first column and the second, beside it or under it (`Columns`).
struct Columns<'a> {
    first: First,
    second: Option<Column<'a>>,
    /// Where the second's content begins from the card's frame, where it
    /// stands beside the first; nothing where it stands under it.
    beside: Option<f32>,
}

impl<'a> Columns<'a> {
    /// The two in a card's frame `inner` wide: the second beside the first
    /// from [`SECOND_FROM`], where the ring stands beside its rows and
    /// [`SECOND_LEAST`] are left for it.
    fn new(first: First, second: Option<Column<'a>>, inner: f32) -> Self {
        let beside = second
            .as_ref()
            .and_then(|_| first.end(inner))
            .filter(|left| inner >= SECOND_FROM && inner - left - BODY_SIDE >= SECOND_LEAST);
        Self {
            first,
            second,
            beside,
        }
    }

    /// Where the second column begins under a first column `first` tall,
    /// from the body's top: 14 px under the first's content, or at the
    /// body's padding where the first is nothing.
    fn under(first: f32) -> f32 {
        if first > 0.0 {
            first - BODY_BOTTOM + SECOND_GAP
        } else {
            BODY_TOP
        }
    }

    /// How tall the body comes out inside a card's frame `inner` wide.
    fn height(&self, painter: &Painter, inner: f32, palette: &Palette) -> f32 {
        let first = self.first.height(inner);
        let Some(second) = &self.second else {
            return first;
        };
        match self.beside {
            Some(left) => first.max(
                BODY_TOP + second.height(painter, inner - left - BODY_SIDE, palette) + BODY_BOTTOM,
            ),
            None => {
                Self::under(first)
                    + second.height(painter, inner - 2.0 * BODY_SIDE, palette)
                    + BODY_BOTTOM
            }
        }
    }

    /// Draws them under the head, from `top`, inside the card's frame; says
    /// where the second column's content stands, where there is one.
    #[expect(
        clippy::too_many_arguments,
        reason = "their place, what they draw and the frame's state"
    )]
    fn show(
        &self,
        ui: &Ui,
        id: Id,
        inner: Rect,
        top: f32,
        space: Option<&Space>,
        palette: &Palette,
        state: &mut State,
        words: &dyn Words,
    ) -> Option<Rect> {
        self.first.show(ui, id, inner, top, space, palette, state);
        let second = self.second.as_ref()?;
        let (x, y, width) = match self.beside {
            Some(left) => (
                inner.min.x + left,
                top + BODY_TOP,
                inner.width() - left - BODY_SIDE,
            ),
            None => (
                inner.min.x + BODY_SIDE,
                top + Self::under(self.first.height(inner.width())),
                inner.width() - 2.0 * BODY_SIDE,
            ),
        };
        second.show(ui, id.with("second"), x, y, width, palette, state, words);
        Some(Rect::from_min_size(
            pos2(x, y),
            vec2(width, second.height(ui.painter(), width, palette)),
        ))
    }
}

fn head_of<'a>(disk: &'a Disk, tag: Option<&Tag>) -> Head<'a> {
    Head {
        name: &disk.model,
        // Every drive's card.
        glyph: Some(Page::Drives.glyph()),
        page: Some(Page::Drives),
        aside: disk.remark.as_deref(),
        why: disk.remark_why.as_deref(),
        badges: tag
            .map(|tag| Inline::of(tag.width(), tag.height(), tag.baseline()))
            .into_iter()
            .collect(),
        actions: Vec::new(),
        mono: false,
        ..Head::default()
    }
}

fn lay<'a>(
    painter: &Painter,
    width: f32,
    disk: &'a Disk,
    now: u64,
    palette: &Palette,
    words: &dyn Words,
) -> Laid<'a> {
    let inner = width - 2.0;
    let tag = verdict_tag(painter, disk, palette, words);
    let head = head::height(painter, inner, &head_of(disk, tag.as_ref()), palette);
    let body = Columns::new(
        First::of(painter, inner, disk, now, palette, words),
        Column::new(
            painter,
            (disk.life.as_ref(), disk.activity.as_ref()),
            now,
            palette,
            words,
        ),
        inner,
    );
    let height = body.height(painter, inner, palette);
    Laid {
        head,
        body,
        height: 2.0 + head + height,
    }
}

/// How tall the card of the `index`th drive comes out at `width`, its frame
/// included.
pub(crate) fn height(ui: &Ui, index: usize, width: f32, cx: &Cx<'_>, _overview: &Overview) -> f32 {
    let speech = cx.state.speech;
    let words: &dyn Words = &*speech;
    disk(index, cx, words).map_or(0.0, |disk| {
        lay(ui.painter(), width, &disk, cx.now, &cx.palette, words).height
    })
}

/// Draws the card of the `index`th drive in `rect`.
pub(crate) fn show(ui: &Ui, index: usize, rect: Rect, cx: &mut Cx<'_>, _overview: &mut Overview) {
    let speech = cx.state.speech;
    let words: &dyn Words = &*speech;
    let Some(disk) = disk(index, cx, words) else {
        return;
    };
    let palette = cx.palette;
    let now = cx.now;
    let painter = ui.painter().clone();
    let laid = lay(&painter, rect.width(), &disk, now, &palette, words);
    let inner = panel(ui, rect, &palette);
    let id = Id::NULL.with(("overview-drive", &disk.key));
    let tag = verdict_tag(&painter, &disk, &palette, words);
    let placed = head::show(
        ui,
        id.with("head"),
        inner,
        &head_of(&disk, tag.as_ref()),
        &palette,
        cx.state,
    );
    if let (Some(tag), Some(at)) = (&tag, placed.badges.first()) {
        tag.show(
            ui,
            id.with("verdict"),
            *at,
            disk.judged_why.as_deref(),
            &palette,
            cx.state,
        );
    }
    let second = laid.body.show(
        ui,
        id,
        inner,
        inner.min.y + laid.head,
        disk.space.as_ref(),
        &palette,
        cx.state,
        words,
    );
    #[cfg(test)]
    #[cfg(feature = "mock")]
    if let Some(rect) = second {
        super::noted::with(|noted| {
            noted.seconds.push(super::noted::Second {
                drive: disk.key.clone(),
                rect,
                beside: laid.body.beside.is_some(),
            });
        });
    }
    #[cfg(not(all(test, feature = "mock")))]
    let _ = second;
}

/// The ring and the rows of a drive with letters, laid out.
struct SpaceBody<'a> {
    dial: Option<&'a Dial>,
    parts: &'a Parts,
    warmth: Option<&'a Warmth>,
    beside: bool,
}

impl SpaceBody<'_> {
    /// Draws it under the head, from `top`, inside the card's frame.
    #[expect(
        clippy::too_many_arguments,
        reason = "its place, what it draws and the frame's state"
    )]
    fn show(
        &self,
        ui: &Ui,
        id: Id,
        inner: Rect,
        top: f32,
        space: &Space,
        palette: &Palette,
        state: &mut State,
    ) {
        let dial_height = self.dial.map_or(0.0, |dial| dial.height(self.beside));
        let (dial_width, column_width) = space_widths(self.dial, self.beside, inner.width());
        let rows_width = column_width - 2.0 * BODY_SIDE;
        let column = column_height(self.parts, self.warmth, rows_width);
        let tallest = if self.beside {
            dial_height.max(column)
        } else {
            0.0
        };
        // Beside one another, each in the middle of the taller;
        // the ring over the rows otherwise.
        let (dial_top, column_top, column_left) = if self.beside {
            (
                top + (tallest - dial_height) / 2.0,
                top + (tallest - column) / 2.0,
                inner.min.x + dial_width,
            )
        } else {
            (top, top + dial_height, inner.min.x)
        };
        if let Some(dial) = self.dial {
            dial.paint(
                ui.painter(),
                Rect::from_min_size(pos2(inner.min.x, dial_top), vec2(dial_width, dial_height)),
                space,
                palette,
            );
        }
        let rows_left = column_left + BODY_SIDE;
        let parts_width = self.parts.width(rows_width);
        let mut y = column_top + BODY_TOP;
        y += self
            .parts
            .paint(ui, pos2(rows_left, y), parts_width, palette);
        if let Some(warmth) = self.warmth {
            y += BODY_GAP;
            warmth.show(
                ui,
                id.with("warmth"),
                pos2(rows_left, y),
                (rows_width, rows_used(self.parts, Some(warmth), rows_width)),
                palette,
                state,
            );
        }
    }
}

#[cfg(test)]
mod tests {
    //! A drive's tile, by what the service says of it; and its body as it
    //! is laid out and painted - the life, the activity, the temperature
    //! with its threshold, and the second column beside or under the first
    //! (asked for on 2026-11-21).

    use egui::epaint::ClippedShape;
    use hwcockpit_ipc::{DriveAttribute, DriveJudged, DriveProfile, DriveVolume};

    use super::*;
    use crate::charts::hourchart::HourChart;
    use crate::look::DARK;
    use crate::preferences::Preferences;
    use crate::words::Speech;
    use crate::words::locale::Locale;

    const NOW: u64 = 1_700_000_000_000;

    fn speech() -> Speech {
        Speech::new(Locale::restore(Some("de"), None, "de-DE"))
    }

    fn a_disk() -> DriveInfo {
        let row = |key: &str, number: u8, raw: u64, threshold: u8| DriveAttribute {
            key: key.to_owned(),
            number: Some(number),
            quantity: "count".to_owned(),
            raw,
            current: Some(200),
            worst: Some(200),
            threshold: Some(threshold),
        };
        DriveInfo {
            prefix: "storage/1".to_owned(),
            number: 1,
            model: "WDC WD30EFRX-68EUZN0".to_owned(),
            bus: "ata".to_owned(),
            spins: Some(true),
            attributes: vec![
                row("reallocated-sectors", 5, 0, 140),
                row("pending-sectors", 197, 8, 0),
            ],
            ..DriveInfo::default()
        }
    }

    fn tile(drive: &DriveInfo, health: Health) -> Disk {
        let speech = speech();
        disk_of(
            drive,
            Read {
                health,
                ..Read::default()
            },
            NOW,
            &DARK,
            &*speech,
        )
    }

    #[test]
    fn takes_the_service_s_verdict_for_a_hard_disk_and_names_the_row_it_rests_on() {
        let speech = speech();
        let drive = DriveInfo {
            judged: Some(DriveJudged {
                verdict: "watch".to_owned(),
                attribute: Some(197),
            }),
            ..a_disk()
        };
        let tile = tile(&drive, Health::default());
        assert_eq!(tile.judged, Some(Verdict::Watch));
        let why = tile.judged_why.expect("a sentence");
        assert_eq!(
            why,
            speech.drive_disk_verdict_why("watch", Some(("pending-sectors", 197)))
        );
        assert!(why.contains("Schwebende Sektoren (197)"), "{why}");
        assert_eq!(tile.remark.as_deref(), Some(speech.drives_health_beat()));
        assert_eq!(
            tile.remark_why.as_deref(),
            Some(speech.drives_health_beat_disk_why())
        );
    }

    #[test]
    fn says_that_a_hard_disk_sleeps_and_since_when_in_the_beat_s_place() {
        let speech = speech();
        let since = NOW - 6 * 60_000;
        let drive = DriveInfo {
            judged: Some(DriveJudged {
                verdict: "healthy".to_owned(),
                attribute: None,
            }),
            asleep_since: Some(since),
            ..a_disk()
        };
        let tile = tile(&drive, Health::default());
        let remark = tile.remark.expect("a remark");
        assert_eq!(remark, speech.drive_asleep(since, NOW));
        let clock = remark.strip_prefix("schläft seit ").expect("the words");
        assert_eq!(clock.len(), 5, "{clock}");
        assert_eq!(tile.remark_why.as_deref(), Some(speech.drive_asleep_why()));
        assert_eq!(tile.judged, Some(Verdict::Healthy));
        // Past midnight, the day as well.
        let long = DriveInfo {
            asleep_since: Some(NOW - 30 * 3_600_000),
            ..a_disk()
        };
        let remark = tile_of_long(&long);
        assert!(remark.contains('.') && remark.contains(", "), "{remark}");
    }

    fn tile_of_long(drive: &DriveInfo) -> String {
        tile(drive, Health::default()).remark.expect("a remark")
    }

    /// "A drive without a medium has no card on the overview" (asked for on
    /// 2026-11-21): a reader with no card in it none, the same reader with
    /// a card in it one, and a drive that says neither one.
    #[test]
    fn a_drive_without_a_medium_has_no_card_and_the_same_with_a_medium_has() {
        let reader = DriveInfo {
            bus: "usb".to_owned(),
            removable: true,
            attributes: Vec::new(),
            spins: None,
            ..a_disk()
        };
        let with = |medium| DriveInfo {
            medium,
            ..reader.clone()
        };
        assert!(!carded(&with(Some(false))));
        assert!(carded(&with(Some(true))));
        assert!(carded(&with(None)));
        assert!(carded(&a_disk()));
    }

    #[test]
    fn keeps_the_window_s_own_verdict_and_its_beat_for_a_drive_the_service_does_not_judge() {
        let speech = speech();
        let drive = DriveInfo {
            attributes: Vec::new(),
            spins: Some(false),
            ..a_disk()
        };
        let none = tile(&drive, Health::default());
        assert_eq!(
            (none.judged, none.judged_why, none.remark, none.remark_why),
            (None, None, None, None)
        );
        let judged = tile(
            &drive,
            Health {
                errors: Some(0.0),
                ..Health::default()
            },
        );
        assert_eq!(judged.judged, Some(Verdict::Healthy));
        assert_eq!(judged.judged_why, Some(speech.drive_verdict_why("healthy")));
        assert_eq!(judged.remark.as_deref(), Some(speech.drives_health_beat()));
        assert_eq!(
            judged.remark_why.as_deref(),
            Some(speech.drives_health_beat_why())
        );
    }

    const GIB: u64 = 1024 * 1024 * 1024;

    /// A tile of the overview at 1240 by 760: two to a row on a page of 977.
    const TILE: f32 = 482.5;

    /// The made-up machine's NVMe drive as the service describes it: two
    /// letters, a warning threshold of 85 °C, a spare's threshold of 10 %.
    fn an_nvme() -> DriveInfo {
        let volume = |letter: &str, total: u64, free: u64| DriveVolume {
            letter: letter.to_owned(),
            total: Some(total * GIB),
            free: Some(free * GIB),
        };
        DriveInfo {
            prefix: "storage/0".to_owned(),
            number: 0,
            model: "Samsung SSD 970 EVO Plus 500GB".to_owned(),
            bus: "nvme".to_owned(),
            bytes: Some(500_107_862_016),
            spins: Some(false),
            volumes: vec![volume("C", 250, 61), volume("D", 214, 133)],
            warning: Some(85.0),
            critical: Some(86.0),
            attributes: vec![DriveAttribute {
                key: "available-spare-threshold".to_owned(),
                quantity: "percent".to_owned(),
                raw: 10,
                ..DriveAttribute::default()
            }],
            ..DriveInfo::default()
        }
    }

    /// A USB stick: a medium and one letter, no health passed on, and no
    /// temperature sensor in the layout.
    fn a_stick() -> DriveInfo {
        DriveInfo {
            prefix: "storage/2".to_owned(),
            number: 2,
            model: "USB DISK 3.0".to_owned(),
            bus: "usb".to_owned(),
            bytes: Some(61_530_439_680),
            removable: true,
            medium: Some(true),
            volumes: vec![DriveVolume {
                letter: "F".to_owned(),
                total: Some(57 * GIB),
                free: Some(41 * GIB),
            }],
            why: Some("drive_silent".to_owned()),
            ..DriveInfo::default()
        }
    }

    /// What a drive is doing: 4 % busy, the rates as given, no hour.
    fn doing(read: Option<&str>, written: Option<&str>) -> Activity {
        let rate =
            |figure: Option<&str>| figure.map(|figure| (figure.to_owned(), "MiB/s".to_owned()));
        Activity {
            busy: Some(4.0),
            quality: None,
            read: rate(read),
            written: rate(written),
            chart: HourChart::default(),
            facts: Vec::new(),
        }
    }

    /// The NVMe drive as the frame reads it: 37 °C, 97 % of its life left,
    /// its spare whole, busy with both rates.
    fn nvme_read() -> Read {
        Read {
            health: Health {
                life_left: Some(97.0),
                spare: Some(100.0),
                errors: Some(0.0),
            },
            warm: true,
            temperature: Some(37.0),
            quality: None,
            activity: Some(doing(Some("12,4"), Some("3,1"))),
        }
    }

    /// What a stick is doing with this hour of its share behind it, worked
    /// out as the card works it out (`activity_of`).
    fn doing_for_an_hour(values: &[f64]) -> Activity {
        use crate::charts::history::Readings;
        use crate::pages::overview::figures::Lookup;
        let speech = speech();
        let model = crate::model::Model {
            sensors: vec![
                serde_json::from_value(serde_json::json!({
                    "id": "storage/2/load/activity", "kind": "load", "name": "Activity",
                }))
                .expect("a sensor"),
            ],
            now: vec![values.last().copied()],
            ..crate::model::Model::default()
        };
        #[expect(clippy::cast_precision_loss, reason = "a few moments")]
        let moments: Vec<f64> = (0..values.len())
            .map(|at| 1_700_000_000.0 + at as f64)
            .collect();
        let values: Vec<Option<f64>> = values.iter().copied().map(Some).collect();
        activity_of(
            "storage/2",
            &Lookup::of(&model),
            &|_: &str| Readings::given(&moments, &values),
            &*speech,
        )
        .expect("an activity")
    }

    /// A stick as the frame reads it: what it is doing, nothing else.
    fn stick_read(activity: Activity) -> Read {
        Read {
            activity: Some(activity),
            ..Read::default()
        }
    }

    fn disk_with(drive: &DriveInfo, read: Read) -> Disk {
        let speech = speech();
        disk_of(drive, read, NOW, &DARK, &*speech)
    }

    /// The body of a drive's card painted in a card `width` wide: the
    /// shapes, and where its second column's content begins where it stands
    /// beside the first.
    fn painted(disk: &Disk, width: f32) -> (Vec<ClippedShape>, Option<f32>) {
        let speech = speech();
        let ctx = crate::charts::testing::context();
        let mut state = State::from_preferences(&Preferences::default());
        let mut beside = None;
        let shapes = crate::charts::testing::frame(&ctx, 0.0, Vec::new(), |ui| {
            let laid = lay(ui.painter(), width, disk, NOW, &DARK, &*speech);
            let inner = Rect::from_min_size(pos2(1.0, 1.0), vec2(width - 2.0, laid.height - 2.0));
            beside = laid.body.beside;
            laid.body.show(
                ui,
                Id::NULL.with("drive"),
                inner,
                inner.min.y + laid.head,
                disk.space.as_ref(),
                &DARK,
                &mut state,
                &*speech,
            );
        });
        (shapes, beside)
    }

    /// The texts painted, each with its box.
    fn texts_of(shapes: &[ClippedShape]) -> Vec<(String, Rect)> {
        crate::charts::testing::texts(shapes)
    }

    /// The texts the body paints at `width`.
    fn said_at(disk: &Disk, width: f32) -> Vec<String> {
        texts_of(&painted(disk, width).0)
            .into_iter()
            .map(|(text, _)| text)
            .collect()
    }

    /// The rectangles painted in `fill`, `height` high.
    fn filled(shapes: &[ClippedShape], fill: Color32, height: f32) -> Vec<Rect> {
        shapes
            .iter()
            .filter_map(|shape| match &shape.shape {
                egui::Shape::Rect(rect)
                    if rect.fill == fill && (rect.rect.height() - height).abs() < 0.01 =>
                {
                    Some(rect.rect)
                }
                _ => None,
            })
            .collect()
    }

    fn has(said: &[String], text: &str) -> bool {
        said.iter().any(|each| each == text)
    }

    /// "LEBENSDAUER": a drive that counts its wear has the block - its share
    /// left in whole per cent, the bar, the spare with the drive's own
    /// threshold, and for a SATA drive the profile its life was read by
    /// (ADR-0162) -; a stick, a hard disk and a drive that did not answer
    /// have none, and no sentence in its place.
    #[test]
    fn a_drive_that_counts_its_wear_has_the_life_block_and_a_stick_none() {
        let nvme = disk_with(&an_nvme(), nvme_read());
        assert_eq!(
            nvme.life,
            Some(Life {
                left: 97.0,
                spare: Some(100.0),
                spare_limit: Some(10.0),
                source: None,
            })
        );
        let said = said_at(&nvme, TILE);
        for text in [
            "LEBENSDAUER",
            "97 %",
            "übrig",
            "Reserve 100 % · Warnschwelle 10 %",
        ] {
            assert!(has(&said, text), "{text}: {said:?}");
        }
        let (shapes, _) = painted(&nvme, TILE);
        let bar = filled(&shapes, DARK.series[0], crate::pages::storage::rows::TRACK);
        assert_eq!(bar.len(), 1, "{bar:?}");
        let stick = disk_with(&a_stick(), stick_read(doing(Some("1,0"), None)));
        assert_eq!(stick.life, None);
        let said = said_at(&stick, TILE);
        assert!(!has(&said, "LEBENSDAUER"), "{said:?}");
        assert!(has(&said, "AKTIVITÄT"), "{said:?}");
        // A drive that did not answer, though a life stands in the frame.
        let silent = DriveInfo {
            why: Some("drive_silent".to_owned()),
            ..an_nvme()
        };
        assert_eq!(disk_with(&silent, nvme_read()).life, None);
        // A hard disk keeps no life counter.
        let disk = Read {
            warm: true,
            temperature: Some(34.0),
            ..Read::default()
        };
        assert_eq!(disk_with(&a_disk(), disk).life, None);
        // A SATA drive's life read by its maker's profile says so; without a
        // spare, no line of it.
        let samsung = DriveInfo {
            bus: "ata".to_owned(),
            attributes: Vec::new(),
            profile: Some(DriveProfile {
                name: "samsung".to_owned(),
                life: Some(177),
                written: Some(241),
                read: None,
            }),
            ..an_nvme()
        };
        let read = Read {
            health: Health {
                life_left: Some(92.0),
                ..Health::default()
            },
            ..nvme_read()
        };
        let said = said_at(&disk_with(&samsung, read), TILE);
        assert!(has(&said, "92 %"), "{said:?}");
        assert!(has(&said, "laut Samsung-Profil · Attribut 177"), "{said:?}");
        assert!(
            !said.iter().any(|text| text.starts_with("Reserve")),
            "{said:?}"
        );
        let english = Speech::new(Locale::restore(Some("en"), None, "en-GB"));
        assert_eq!(
            english.drive_spare_said(100.0, Some(10.0)),
            "Spare 100 % · warning threshold 10 %"
        );
        assert_eq!(english.drive_spare_said(100.0, None), "Spare 100 %");
    }

    /// "AKTIVITÄT": the share busy with the word after it, each rate only
    /// where the frame has one - both, one, none - and never a nought in
    /// place of a missing one; a share missing now a dash without the word
    /// (ADR-0026); no activity and no life, no second column.
    #[test]
    fn the_activity_says_each_rate_only_where_the_frame_has_one() {
        let speech = speech();
        let rates = |read, written| {
            said_at(
                &disk_with(&a_stick(), stick_read(doing(read, written))),
                TILE,
            )
        };
        let both = rates(Some("12,4"), Some("3,1"));
        for text in [
            "AKTIVITÄT",
            "4,0 %",
            "ausgelastet",
            "Lesen",
            "12,4",
            "Schreiben",
            "3,1",
            "·",
        ] {
            assert!(has(&both, text), "{text}: {both:?}");
        }
        let read = rates(Some("12,4"), None);
        assert!(has(&read, "Lesen"), "{read:?}");
        assert!(!has(&read, "Schreiben") && !has(&read, "·"), "{read:?}");
        let written = rates(None, Some("3,1"));
        assert!(has(&written, "Schreiben"), "{written:?}");
        assert!(
            !has(&written, "Lesen") && !has(&written, "·"),
            "{written:?}"
        );
        let neither = rates(None, None);
        assert!(has(&neither, "AKTIVITÄT"), "{neither:?}");
        // Neither name, nor a figure in a rate's unit.
        assert!(
            !neither
                .iter()
                .any(|text| text == "Lesen" || text == "Schreiben" || text == "MiB/s"),
            "{neither:?}"
        );
        let missing = Activity {
            busy: None,
            ..doing(None, None)
        };
        let said = said_at(&disk_with(&a_stick(), stick_read(missing)), TILE);
        assert!(has(&said, &speech.reading(None, "load")), "{said:?}");
        assert!(!has(&said, "ausgelastet"), "{said:?}");
        let bare = disk_with(&a_stick(), Read::default());
        let ctx = crate::charts::testing::context();
        crate::charts::testing::frame(&ctx, 0.0, Vec::new(), |ui| {
            let laid = lay(ui.painter(), TILE, &bare, NOW, &DARK, &*speech);
            assert!(
                laid.body.second.is_none(),
                "a second column with nothing in it"
            );
        });
        let english = Speech::new(Locale::restore(Some("en"), None, "en-GB"));
        assert_eq!(english.drive_busy(), "busy");
    }

    /// The hour of an idle drive stands as tall under the rates as a busy
    /// one's, at the same place under the block's label and with its two
    /// figures as far apart (asked for on 2026-11-21): the axis frames the
    /// whole share - "100,0" over "0,0" - either way.
    #[test]
    fn an_idle_drive_s_hour_stands_as_tall_as_a_busy_one_s() {
        let place = |values: &[f64]| {
            let disk = disk_with(&a_stick(), stick_read(doing_for_an_hour(values)));
            let texts = texts_of(&painted(&disk, TILE).0);
            let at = |text: &str| {
                texts
                    .iter()
                    .find(|(said, _)| said == text)
                    .map_or_else(|| panic!("{text}: {texts:?}"), |(_, rect)| *rect)
            };
            (at("AKTIVITÄT"), at("100,0"), at("0,0"))
        };
        let (label, top, foot) = place(&[0.5, 0.6, 0.5, 1.1, 0.4, 0.6]);
        let (busy_label, busy_top, busy_foot) = place(&[1.0, 80.0, 3.0, 40.0, 2.0, 1.0]);
        let gap = foot.center().y - top.center().y;
        let busy_gap = busy_foot.center().y - busy_top.center().y;
        assert!((gap - busy_gap).abs() < 0.01, "{gap} {busy_gap}");
        assert!(
            (top.min.y - label.min.y - (busy_top.min.y - busy_label.min.y)).abs() < 0.01,
            "{top:?} {label:?} {busy_top:?} {busy_label:?}"
        );
        assert!(
            gap > crate::charts::hour_chart::HEIGHT * 0.8,
            "{gap}: the figures over the drawing's height"
        );
    }

    /// "warnt ab": where the drive names a warning threshold, the threshold
    /// after the figure and the thin bar, filled to the reading's share of
    /// it, its end marked; without one the figure alone; and for a reading
    /// missing now the threshold and no bar.
    #[test]
    fn the_temperature_names_the_drive_s_warning_threshold_with_a_bar_to_it() {
        let named = disk_with(&an_nvme(), nvme_read());
        assert_eq!(named.warning, Some(85.0));
        let (shapes, _) = painted(&named, TILE);
        let said: Vec<String> = texts_of(&shapes)
            .into_iter()
            .map(|(text, _)| text)
            .collect();
        assert!(has(&said, "37,0 °C"), "{said:?}");
        assert!(has(&said, "· warnt ab 85 °C"), "{said:?}");
        let ends = filled(&shapes, DARK.warn, THIN_END);
        assert_eq!(ends.len(), 1, "{ends:?}");
        let track = filled(&shapes, DARK.line, THIN);
        let fill = filled(&shapes, DARK.series[1], THIN);
        assert_eq!((track.len(), fill.len()), (1, 1));
        let share = fill[0].width() / track[0].width();
        assert!((share - 37.0 / 85.0).abs() < 0.01, "{share}");
        assert!(
            (ends[0].max.x - track[0].max.x).abs() < 1.0,
            "{ends:?} {track:?}"
        );
        // No warning threshold - a critical one alone: the figure alone.
        let unnamed = DriveInfo {
            warning: None,
            ..an_nvme()
        };
        let (shapes, _) = painted(&disk_with(&unnamed, nvme_read()), TILE);
        let said: Vec<String> = texts_of(&shapes)
            .into_iter()
            .map(|(text, _)| text)
            .collect();
        assert!(has(&said, "37,0 °C"), "{said:?}");
        assert!(!said.iter().any(|text| text.contains("warnt")), "{said:?}");
        assert_eq!(filled(&shapes, DARK.warn, THIN_END).len(), 0);
        assert_eq!(filled(&shapes, DARK.line, THIN).len(), 0);
        // A reading missing now: the threshold still said, no bar.
        let missing = Read {
            temperature: None,
            ..nvme_read()
        };
        let (shapes, _) = painted(&disk_with(&an_nvme(), missing), TILE);
        let said: Vec<String> = texts_of(&shapes)
            .into_iter()
            .map(|(text, _)| text)
            .collect();
        assert!(has(&said, "· warnt ab 85 °C"), "{said:?}");
        assert_eq!(filled(&shapes, DARK.warn, THIN_END).len(), 0);
        let english = Speech::new(Locale::restore(Some("en"), None, "en-GB"));
        assert_eq!(english.drive_warns_from(85.0), "warns at 85 °C");
    }

    /// The temperature's line is left out for a drive the layout places no
    /// temperature sensor for - a USB stick, whose card is its ring, its
    /// rows and its activity and nothing else -, and is "–" for one whose
    /// sensor has no reading now (ADR-0026).
    #[test]
    fn the_temperature_is_left_out_without_a_sensor_and_a_dash_without_a_reading() {
        let speech = speech();
        let stick = disk_with(&a_stick(), stick_read(doing(Some("1,0"), Some("0,5"))));
        assert!(!stick.warm);
        let said = said_at(&stick, TILE);
        assert!(!has(&said, speech.drive_temperature()), "{said:?}");
        for text in ["LAUFWERK F:", "Belegt", "Frei", "Gesamt", "AKTIVITÄT"] {
            assert!(has(&said, text), "{text}: {said:?}");
        }
        assert!(!has(&said, "LEBENSDAUER"), "{said:?}");
        assert_eq!((stick.judged, stick.remark), (None, None));
        // The sensor there, its reading missing now: the dash.
        let silent = Read {
            temperature: None,
            ..nvme_read()
        };
        let said = said_at(&disk_with(&an_nvme(), silent), TILE);
        assert!(has(&said, speech.drive_temperature()), "{said:?}");
        assert!(has(&said, &speech.reading(None, "temperature")), "{said:?}");
        // No letter and no sensor: no line of a temperature either.
        let bare = DriveInfo {
            volumes: Vec::new(),
            ..a_stick()
        };
        let said = said_at(&disk_with(&bare, stick_read(doing(None, None))), TILE);
        assert!(!has(&said, speech.drive_temperature()), "{said:?}");
        assert!(has(&said, "AKTIVITÄT"), "{said:?}");
    }

    /// The second column beside the ring and its rows from 720 px inside
    /// the card - the 752 px of a tile in a window 1780 wide -, its content
    /// 24 px after the rows' longest line, and under them in the 482.5 of a
    /// tile as the window opens; under the temperature, across the card,
    /// where there is no ring.
    #[test]
    fn the_second_column_stands_beside_the_rows_in_a_wide_card_and_under_them_in_a_narrow_one() {
        let nvme = disk_with(&an_nvme(), nvme_read());
        assert!(painted(&nvme, 752.0).1.is_some());
        assert_eq!(painted(&nvme, TILE).1, None);
        assert!(painted(&nvme, SECOND_FROM + 2.0).1.is_some());
        assert_eq!(painted(&nvme, SECOND_FROM + 1.5).1, None);
        let place = |width: f32, text: &str| {
            texts_of(&painted(&nvme, width).0)
                .into_iter()
                .find(|(said, _)| said == text)
                .map_or_else(|| panic!("{text} at {width}"), |(_, rect)| rect)
        };
        // Beside: the life's label 24 px after the widest of the rows and the
        // temperature's line, at the top of the body beside the ring's label.
        let rows_end = ["465,8 GiB", "· warnt ab 85 °C"]
            .into_iter()
            .map(|text| place(752.0, text).max.x)
            .fold(0.0, f32::max);
        let life = place(752.0, "LEBENSDAUER");
        assert!(
            (life.min.x - rows_end - 2.0 * BODY_SIDE).abs() < 1.5,
            "{life:?} {rows_end}"
        );
        let label = place(752.0, "BELEGUNG");
        assert!((life.min.y - label.min.y).abs() < 4.0, "{life:?} {label:?}");
        let activity = place(752.0, "AKTIVITÄT");
        assert!((activity.min.x - life.min.x).abs() < 0.5 && activity.min.y > life.max.y);
        // Under: the life under the temperature, at the body's left edge.
        let warmth = place(TILE, "· warnt ab 85 °C");
        let life = place(TILE, "LEBENSDAUER");
        let label = place(TILE, "BELEGUNG");
        assert!(
            life.min.y > warmth.max.y + SECOND_GAP,
            "{life:?} {warmth:?}"
        );
        assert!((life.min.x - label.min.x).abs() < 0.5, "{life:?} {label:?}");
        // No ring - no letter: under the temperature, however wide.
        let unlettered = DriveInfo {
            volumes: Vec::new(),
            ..an_nvme()
        };
        let unlettered = disk_with(&unlettered, nvme_read());
        assert_eq!(painted(&unlettered, 900.0).1, None);
        let texts = texts_of(&painted(&unlettered, 900.0).0);
        let at = |text: &str| {
            texts
                .iter()
                .find(|(said, _)| said == text)
                .map_or_else(|| panic!("{text}"), |(_, rect)| *rect)
        };
        assert!(at("LEBENSDAUER").min.y > at("· warnt ab 85 °C").max.y);
    }
}
