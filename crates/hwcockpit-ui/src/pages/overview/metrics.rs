// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Several small readings beside one another, as the processor's and the
//! graphics' cards set them: as many per row as fit in tracks of 94 px at
//! the least, 8 px between the rows and 14 px between the
//! tracks, sharing what is left - or abreast,
//! every reading in one row of equal tracks 10 px apart, each cut
//! short to its track.

use egui::{Id, Painter, Rect, Ui, pos2, vec2};

use crate::look::{self, Palette};
use crate::shell::State;
use crate::words::Words;

use crate::pages::overview::metric::{self, Metric};

/// The least a track is wide; the tracks share what is left.
const TRACK: f32 = 94.0;

/// How the readings stand.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Flow {
    /// As many per row as fit.
    Fit,
    /// All in one row.
    Abreast,
}

/// How many tracks a row has and how wide each is.
fn tracks(width: f32, count: usize, flow: Flow) -> (usize, f32) {
    let count = count.max(1);
    let (columns, gap) = match flow {
        Flow::Abreast => (count, look::SPACE[4]),
        Flow::Fit => {
            let gap = look::SPACE[6];
            #[expect(
                clippy::cast_possible_truncation,
                clippy::cast_sign_loss,
                reason = "a handful of tracks"
            )]
            let fit = (((width + gap) / (TRACK + gap)).floor() as usize).max(1);
            // `auto-fit` folds the tracks no reading takes, and the ones
            // that are taken share their room.
            (fit.min(count), gap)
        }
    };
    #[expect(clippy::cast_precision_loss, reason = "a handful of tracks")]
    let each = (width - gap * (columns - 1) as f32) / columns as f32;
    (columns, each)
}

/// The gap between two tracks of a row.
fn column_gap(flow: Flow) -> f32 {
    match flow {
        Flow::Abreast => look::SPACE[4],
        Flow::Fit => look::SPACE[6],
    }
}

/// How tall the readings come out at `width`.
pub(crate) fn height(
    painter: &Painter,
    width: f32,
    metrics: &[Metric<'_>],
    flow: Flow,
    now: u64,
    palette: &Palette,
    words: &dyn Words,
) -> f32 {
    if metrics.is_empty() {
        return 0.0;
    }
    let (columns, _) = tracks(width, metrics.len(), flow);
    let rows: Vec<f32> = metrics
        .chunks(columns)
        .map(|row| {
            row.iter()
                .map(|each| metric::height(painter, each, now, palette, words))
                .fold(0.0, f32::max)
        })
        .collect();
    #[expect(clippy::cast_precision_loss, reason = "a row or two")]
    let gaps = rows.len().saturating_sub(1) as f32 * look::SPACE[3];
    rows.iter().sum::<f32>() + gaps
}

/// Draws the readings from the top left of `rect`, as wide as it; says how
/// tall they came out.
#[expect(
    clippy::too_many_arguments,
    reason = "the readings, their place, the moment and the frame's state"
)]
pub(crate) fn show(
    ui: &Ui,
    id: Id,
    rect: Rect,
    metrics: &[Metric<'_>],
    flow: Flow,
    now: u64,
    palette: &Palette,
    words: &dyn Words,
    state: &mut State,
) -> f32 {
    if metrics.is_empty() {
        return 0.0;
    }
    let painter = ui.painter();
    let (columns, each) = tracks(rect.width(), metrics.len(), flow);
    let mut y = rect.min.y;
    for (row_at, row) in metrics.chunks(columns).enumerate() {
        let tall = row
            .iter()
            .map(|each| metric::height(painter, each, now, palette, words))
            .fold(0.0, f32::max);
        for (at, reading) in row.iter().enumerate() {
            #[expect(clippy::cast_precision_loss, reason = "a handful of tracks")]
            let x = rect.min.x + at as f32 * (each + column_gap(flow));
            metric::show(
                ui,
                id.with((row_at, at)),
                Rect::from_min_size(pos2(x, y), vec2(each, tall)),
                reading,
                now,
                palette,
                words,
                state,
            );
        }
        y += tall + look::SPACE[3];
    }
    y - look::SPACE[3] - rect.min.y
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_row_holds_as_many_tracks_as_fit_and_no_more_than_it_has_readings() {
        // Three readings in 296 px: three tracks of 94 and two gaps of 16
        // are 314, so two to a row.
        assert_eq!(tracks(296.0, 3, Flow::Fit).0, 2);
        assert_eq!(tracks(400.0, 3, Flow::Fit).0, 3);
        assert_eq!(tracks(400.0, 2, Flow::Fit), (2, 193.0));
        // Abreast, whatever the width.
        let (columns, each) = tracks(296.0, 3, Flow::Abreast);
        assert_eq!(columns, 3);
        assert!((each - (296.0 - 20.0) / 3.0).abs() < 1e-4);
    }
}
