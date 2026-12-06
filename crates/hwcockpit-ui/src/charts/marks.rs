// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Where the label of a mark is written against its line, and where the
//! moments across a chart's time axis are written.
//!
//! Every chart but one writes a mark's label above the right-hand end of its
//! line and asks nothing. The processor's hour may draw three marks that
//! stand four pixels apart (ADR-0150), so a mark may say that its label gives
//! way, and [`label_sides`] says where it goes. A mark that does not is
//! written above its line whatever stands there.
//!
//! Arithmetic only, in the pixels of the chart, top to bottom: nothing here
//! draws, and what a label measures is handed in.

#![expect(
    clippy::indexing_slicing,
    reason = "indexes from before the lint; replaced by `get` and iterators when this file is next worked on"
)]
/// One mark as the placing needs it (`Placing`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Placing {
    /// Where its line is drawn, from the top.
    pub(crate) y: f64,
    /// Whether its label may be moved where its usual place is taken.
    pub(crate) yields: bool,
    /// How tall the ink of its label is.
    pub(crate) tall: f64,
    /// How far the ink of its label stands above the line where the chart
    /// writes it the way it always did.
    pub(crate) lift: f64,
}

/// Where a label is written against its line.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Side {
    Above,
    Under,
}

/// A label, placed: on which side of its line, and how far its ink keeps
/// off it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Placed {
    pub(crate) side: Side,
    pub(crate) off: f64,
}

/// What the placing keeps to, in the same pixels as the lines (`Room`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Room {
    /// How far the ink of a label keeps off its own line where there is room.
    pub(crate) gap: f64,
    /// The least air between a label's ink and anything else.
    pub(crate) tight: f64,
    /// The top and the bottom of the plotting area.
    pub(crate) top: f64,
    pub(crate) bottom: f64,
}

/// A stretch of the chart from one edge to the other.
pub(crate) type Stretch = (f64, f64);

/// The stretch the ink of a label covers, placed like that.
fn ink_of(mark: &Placing, placed: Placed) -> Stretch {
    match placed.side {
        Side::Above => (mark.y - placed.off - mark.tall, mark.y - placed.off),
        Side::Under => (mark.y + placed.off, mark.y + placed.off + mark.tall),
    }
}

/// Where each label is written, in the order of `marks`.
///
/// The marks that do not yield are placed first, above their lines at their
/// own lift. The others follow from the top of the picture down, and each
/// takes the first of these that is free: above its line, the gap off it;
/// under it; above, in the middle of the room between its line and whatever
/// stands over it; under, likewise. Where none is free the label stays above
/// at the gap - no label is left out.
pub(crate) fn label_sides(marks: &[Placing], room: Room) -> Vec<Placed> {
    let usual = Placed {
        side: Side::Above,
        off: room.gap,
    };
    let mut placed: Vec<Placed> = marks
        .iter()
        .map(|mark| {
            if mark.yields {
                usual
            } else {
                Placed {
                    side: Side::Above,
                    off: mark.lift,
                }
            }
        })
        .collect();
    let mut taken: Vec<Stretch> = Vec::new();
    let drawn = |mark: &Placing| mark.y >= room.top && mark.y <= room.bottom;
    let others = |at: usize, taken: &[Stretch]| -> Vec<Stretch> {
        marks
            .iter()
            .enumerate()
            .filter(|(index, other)| *index != at && drawn(other))
            .map(|(_, other)| (other.y, other.y))
            .chain(taken.iter().copied())
            .collect()
    };
    let free = |at: usize, mark: &Placing, place: Placed, taken: &[Stretch]| -> bool {
        let (from, to) = ink_of(mark, place);
        if from < room.top || to > room.bottom {
            return false;
        }
        !others(at, taken)
            .iter()
            .any(|(low, high)| *low < to + room.tight && *high > from - room.tight)
    };
    let squeezed = |at: usize, mark: &Placing, side: Side, taken: &[Stretch]| -> Option<Placed> {
        let edges = others(at, taken)
            .into_iter()
            .map(|(low, high)| if side == Side::Above { high } else { low })
            .chain(std::iter::once(if side == Side::Above {
                room.top
            } else {
                room.bottom
            }))
            .filter(|edge| {
                if side == Side::Above {
                    *edge < mark.y
                } else {
                    *edge > mark.y
                }
            });
        let nearest = if side == Side::Above {
            edges.fold(f64::NEG_INFINITY, f64::max)
        } else {
            edges.fold(f64::INFINITY, f64::min)
        };
        let slot = (mark.y - nearest).abs();
        if !slot.is_finite() || slot < mark.tall + 2.0 * room.tight {
            return None;
        }
        Some(Placed {
            side,
            off: (slot - mark.tall) / 2.0,
        })
    };

    for (mark, place) in marks.iter().zip(&placed) {
        if !mark.yields && drawn(mark) {
            taken.push(ink_of(mark, *place));
        }
    }
    let mut yielding: Vec<usize> = (0..marks.len()).filter(|at| marks[*at].yields).collect();
    yielding.sort_by(|one, other| marks[*one].y.total_cmp(&marks[*other].y));
    for at in yielding {
        let mark = &marks[at];
        let tries = [
            Some(usual),
            Some(Placed {
                side: Side::Under,
                off: room.gap,
            }),
            squeezed(at, mark, Side::Above, &taken),
            squeezed(at, mark, Side::Under, &taken),
        ];
        let place = tries
            .into_iter()
            .flatten()
            .find(|tried| free(at, mark, *tried, &taken))
            .unwrap_or(usual);
        placed[at] = place;
        if drawn(mark) {
            taken.push(ink_of(mark, place));
        }
    }
    placed
}

/// A moment across a chart's time axis (ADR-0210; `Moment`): when something
/// changed, and what it changed to.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Moment {
    /// When, in milliseconds since 1970 - the clock of a frame's `t`.
    pub(crate) at: u64,
    /// What it was, written small at its line.
    pub(crate) label: String,
}

/// The moments that fall inside the time a chart draws, oldest first.
/// `from` and `to` are the ends of the time axis in
/// seconds; a moment outside them is not drawn at all.
pub(crate) fn moments_within(moments: &[Moment], from: f64, to: f64) -> Vec<Moment> {
    let mut within: Vec<Moment> = moments
        .iter()
        .filter(|moment| {
            #[expect(clippy::cast_precision_loss, reason = "milliseconds since 1970")]
            let at = moment.at as f64 / 1000.0;
            at.is_finite() && at >= from && at <= to
        })
        .cloned()
        .collect();
    within.sort_by_key(|moment| moment.at);
    within
}

/// One upright line as the placing of its label needs it (`Upright`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Upright {
    /// Where the line is drawn, across the chart.
    pub(crate) x: f64,
    /// How wide its label is.
    pub(crate) wide: f64,
}

/// On which side of its line a moment's label is written (`Beside`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Beside {
    After,
    Before,
}

/// What the placing of the moments' labels keeps to, across (`Across`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Across {
    /// How far a label keeps off its own line.
    pub(crate) gap: f64,
    /// The least air between a label and anything else already written.
    pub(crate) tight: f64,
    /// The left and the right edge of the plotting area.
    pub(crate) left: f64,
    pub(crate) right: f64,
}

/// The stretch across a label covers, placed like that.
pub(crate) fn beside_of(line: Upright, side: Beside, room: Across) -> Stretch {
    match side {
        Beside::After => (line.x + room.gap, line.x + room.gap + line.wide),
        Beside::Before => (line.x - room.gap - line.wide, line.x - room.gap),
    }
}

/// Where each moment's label is written, in the order of `lines`, or nowhere:
/// the newest first, after its line where that is free and
/// before it where that is; left out where neither is.
pub(crate) fn upright_sides(
    lines: &[Upright],
    taken: &[Stretch],
    room: Across,
) -> Vec<Option<Beside>> {
    let mut written: Vec<Stretch> = taken.to_vec();
    let mut placed = vec![None; lines.len()];
    let mut newest_first: Vec<usize> = (0..lines.len()).collect();
    newest_first.sort_by(|one, other| lines[*other].x.total_cmp(&lines[*one].x));
    for at in newest_first {
        let line = lines[at];
        let free = |(from, to): Stretch, written: &[Stretch]| {
            from >= room.left
                && to <= room.right
                && !written
                    .iter()
                    .any(|(low, high)| *low < to + room.tight && *high > from - room.tight)
        };
        if let Some(side) = [Beside::After, Beside::Before]
            .into_iter()
            .find(|side| free(beside_of(line, *side, room), &written))
        {
            placed[at] = Some(side);
            written.push(beside_of(line, side, room));
        }
    }
    placed
}

#[cfg(test)]
mod tests {
    use super::*;

    const ROOM: Room = Room {
        gap: 3.0,
        tight: 1.5,
        top: 10.0,
        bottom: 110.0,
    };

    const INK: f64 = 8.0;

    fn fixed(y: f64) -> Placing {
        Placing {
            y,
            yields: false,
            tall: INK,
            lift: 5.5,
        }
    }

    fn yielding(y: f64, tall: f64) -> Placing {
        Placing {
            y,
            yields: true,
            tall,
            lift: 5.5,
        }
    }

    fn at(side: Side, off: f64) -> Placed {
        Placed { side, off }
    }

    #[test]
    fn is_above_its_line_at_its_own_lift_for_a_mark_that_does_not_give_way() {
        assert_eq!(
            label_sides(&[fixed(40.0), fixed(44.0)], ROOM),
            [at(Side::Above, 5.5), at(Side::Above, 5.5)]
        );
    }

    #[test]
    fn is_above_the_gap_off_its_line_for_a_mark_that_gives_way_and_has_the_room() {
        assert_eq!(
            label_sides(&[fixed(30.0), yielding(60.0, INK)], ROOM),
            [at(Side::Above, 5.5), at(Side::Above, 3.0)]
        );
    }

    #[test]
    fn fits_the_exit_between_its_line_and_the_entry_s_and_hangs_the_throttling_point_under_its_own()
    {
        let placed = label_sides(
            &[fixed(30.0), yielding(42.4, INK), yielding(46.1, 10.5)],
            ROOM,
        );
        assert_eq!(placed[0], at(Side::Above, 5.5));
        assert_eq!(placed[1].side, Side::Above);
        assert!((placed[1].off - 2.2).abs() < 1e-5);
        assert_eq!(placed[2], at(Side::Under, 3.0));
    }

    #[test]
    fn goes_by_where_the_lines_stand_and_not_by_the_order_they_came_in() {
        let placed = label_sides(
            &[yielding(46.1, 10.5), fixed(30.0), yielding(42.4, INK)],
            ROOM,
        );
        assert_eq!(placed[0], at(Side::Under, 3.0));
        assert_eq!(placed[1], at(Side::Above, 5.5));
        assert_eq!(placed[2].side, Side::Above);
        assert!((placed[2].off - 2.2).abs() < 1e-5);
    }

    #[test]
    fn keeps_a_label_off_a_label_already_written() {
        assert_eq!(
            label_sides(
                &[fixed(30.0), yielding(34.0, INK), yielding(52.0, INK)],
                ROOM
            ),
            [
                at(Side::Above, 5.5),
                at(Side::Under, 3.0),
                at(Side::Under, 3.0)
            ]
        );
    }

    #[test]
    fn moves_no_label_past_the_foot_of_the_plotting_area() {
        let placed = label_sides(&[yielding(100.0, INK), yielding(104.0, INK)], ROOM);
        assert_eq!(placed, [at(Side::Above, 3.0), at(Side::Above, 3.0)]);
    }

    #[test]
    fn is_not_kept_away_by_a_mark_that_is_off_the_picture() {
        assert_eq!(
            label_sides(
                &[
                    fixed(ROOM.top - 0.4),
                    yielding(ROOM.top + ROOM.gap + INK, INK)
                ],
                ROOM
            ),
            [at(Side::Above, 5.5), at(Side::Above, 3.0)]
        );
    }

    #[test]
    fn stays_above_where_no_place_is_free_and_leaves_no_label_out() {
        assert_eq!(
            label_sides(
                &[
                    yielding(50.0, INK),
                    yielding(54.0, INK),
                    yielding(58.0, INK)
                ],
                ROOM
            ),
            [
                at(Side::Above, 3.0),
                at(Side::Above, 3.0),
                at(Side::Under, 3.0)
            ]
        );
    }

    #[test]
    fn never_squeezes_a_label_closer_than_the_least_air_to_what_stands_over_it() {
        let crowded = label_sides(
            &[fixed(30.0), yielding(40.0, INK), yielding(43.0, INK)],
            ROOM,
        );
        assert_eq!(crowded[1], at(Side::Above, 3.0));
        let alone = label_sides(&[fixed(30.0), yielding(40.0, INK)], ROOM);
        assert_eq!(alone[1], at(Side::Under, 3.0));
    }

    const ACROSS: Across = Across {
        gap: 3.0,
        tight: 2.0,
        left: 50.0,
        right: 650.0,
    };

    fn upright(x: f64) -> Upright {
        Upright { x, wide: 60.0 }
    }

    #[test]
    fn keeps_the_moments_the_time_axis_reaches_oldest_first_its_ends_included() {
        let moment = |at: u64, label: &str| Moment {
            at,
            label: label.to_owned(),
        };
        let moments = [
            moment(36_059_000, "at the end"),
            moment(35_999_999, "a moment before"),
            moment(36_030_000, "inside"),
            moment(36_000_000, "at the start"),
            moment(36_060_001, "a moment after"),
        ];
        let labels: Vec<String> = moments_within(&moments, 36_000.0, 36_059.0)
            .into_iter()
            .map(|one| one.label)
            .collect();
        assert_eq!(labels, ["at the start", "inside", "at the end"]);
    }

    #[test]
    fn writes_a_label_after_its_line_where_there_is_room_and_before_it_where_there_is_not() {
        assert_eq!(
            upright_sides(&[upright(300.0), upright(620.0)], &[], ACROSS),
            [Some(Beside::After), Some(Beside::Before)]
        );
    }

    #[test]
    fn names_the_newest_moment_first_and_leaves_out_a_label_that_has_room_on_neither_side() {
        assert_eq!(
            upright_sides(&[upright(300.0), upright(320.0)], &[], ACROSS),
            [Some(Beside::Before), Some(Beside::After)]
        );
        assert_eq!(
            upright_sides(
                &[upright(300.0), upright(310.0), upright(320.0)],
                &[],
                ACROSS
            ),
            [None, Some(Beside::Before), Some(Beside::After)]
        );
    }

    #[test]
    fn keeps_off_what_is_written_in_the_band_already() {
        assert_eq!(
            upright_sides(&[upright(300.0)], &[(304.0, 380.0)], ACROSS),
            [Some(Beside::Before)]
        );
        assert_eq!(
            upright_sides(&[upright(300.0)], &[(230.0, 296.0), (304.0, 380.0)], ACROSS),
            [None]
        );
    }
}
