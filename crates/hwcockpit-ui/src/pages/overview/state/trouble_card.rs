// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! An output in trouble as a card of the loop's part of the system state
//! (ADR-0241), and the alarms that name an output as its card shows them -
//! a held output's card as well.
//!
//! **The card** stands before the held outputs' cards, in their grid and as
//! wide as they are (`outputs_grid` in `state.rs`), and where the loop does not
//! regulate under its sentence. Its edge is amber, and in the colour of alarm
//! where a high alarm holds for its output ([`edge_of`]). Its head line is a
//! held card's: the name, the role's tag and, behind a dot nobody hears, who
//! drives the output now (`trouble::who_of`) in amber - whole, and under the
//! name where it does not fit beside it, since it is what the card is about;
//! cut with its whole in a tip only where the card is narrower than it. Under
//! the head line the reason's first sentence (`trouble::short_of`), with a mark
//! at its end that opens the whole of it; since when, where the frame says it
//! and no alarm of the output holds; and its alarms. The whole card leads to
//! the control page with its output's row opened, as a held card does
//! (ADR-0165); the marks and "Quittieren" are drawn after its button, so a
//! press on them is theirs.
//!
//! **An alarm on a card** ([`Marked`]): its mark in the form and colour the
//! header's list gives it (`mark_of` and `ink_of` in `alarms.rs`) -
//! ● in the colour of alarm for a high one, ○ in amber for a medium one, ✓
//! in the good colour once it is over - before what it is about, said
//! without the output's name, which the card says already, and a mark that
//! opens what it means and what to do (`alarm_consequence`). Under them its
//! rank and since when (`when_of`), and "Quittieren" while nobody has
//! acknowledged it: beside them where the line has room, under them where
//! not. The acknowledgement is the list's own (`Messages::acknowledge`), so
//! what was acknowledged on a card the list shows at once, and the other way
//! round; while one is on its way, and without the right "Bedienen", the
//! button is off - without the right with the list's sentence why as its
//! tip.
//!
//! To a screen reader a card is an item of the outputs' list: its button,
//! named after the output as a held card's is and described by the reason,
//! then the role's tag, who drives it, the reason, its mark, since when and
//! its alarms - each alarm's rank in words, its mark for the eye alone.

use egui::{Color32, CursorIcon, Id, Painter, Pos2, Rect, Sense, Ui, pos2, vec2};
use hwcockpit_ipc::Alarm;

use super::{
    CARD_BOTTOM, CARD_GAP, CARD_SIDE, CARD_TOP, Cx, SEP, WHO_GAP, dot_after, edge, head_width,
    name_and_role, open_row,
};
use crate::alarms::{active, consequence_of, ink_of, mark_of, unacknowledged, when_of};
use crate::components::clipped::Clipped;
use crate::components::explain::{self, Says};
use crate::components::minor::Minor;
use crate::look::{self, Palette, size};
use crate::pages::overview::trouble::Troubled;
use crate::shell::access::Told;
use crate::shell::focus::Ring;
use crate::shell::text::{Face, Text, baseline_in, line_height, wrapped};
use crate::words::Words;

/// The gap between two alarms on a card (4 px), and above the first where
/// it follows a trouble card's reason (8 px).
const ALARM_GAP: f32 = look::SPACE[1];
const ALARMS_TOP: f32 = look::SPACE[3];

/// The room an alarm's mark takes before what it is about: an em of the
/// text and 4 px. What is under it hangs from there.
const MARK_ROOM: f32 = size::TEXT + look::SPACE[1];

/// The gap between what an alarm is about and the row under it, and
/// between the rows when they wrap (2 px); between the row's parts (8 px).
const ROW_GAP: f32 = look::SPACE[0];
const PARTS_GAP: f32 = look::SPACE[3];

/// An alarm on an output's card, laid out in the card's inner width
/// (`Marked`).
pub(super) struct Marked {
    alarm: Alarm,
    mark: Text,
    /// What it is about, wrapped from [`MARK_ROOM`].
    title: Vec<Text>,
    /// The same in one, for the mark's name.
    title_said: String,
    /// What it means and what to do, behind the mark.
    consequence: String,
    rank: Text,
    when: Text,
    /// How wide "Quittieren" is, while nobody has acknowledged it.
    button: Option<f32>,
    /// Where the row under the title puts the rank, since when and the
    /// button: each one's left from [`MARK_ROOM`], and its row.
    placed: Vec<(f32, usize)>,
}

impl Marked {
    fn of(
        painter: &Painter,
        inner: f32,
        alarm: &Alarm,
        palette: &Palette,
        words: &dyn Words,
    ) -> Self {
        let over = !active(alarm);
        let title_said = words.alarm_title(&alarm.code, None);
        let room = inner - MARK_ROOM;
        let title = wrapped(
            painter,
            &title_said,
            Face::Body,
            size::TEXT,
            if over { palette.ink_dim } else { palette.ink },
            (room - look::SPACE[1] - explain::glyph(size::TEXT)).max(1.0),
            0.0,
        );
        let rank = Text::new(
            painter,
            &words.alarm_rank(&alarm.priority, over),
            Face::Body,
            size::CAPS,
            0.06 * size::CAPS,
            palette.ink_dim,
        );
        let when = Text::new(
            painter,
            &when_of(alarm, words),
            Face::Mono,
            size::SMALL,
            0.0,
            palette.ink_faint,
        );
        let button = unacknowledged(alarm)
            .then(|| Minor::new(painter, words.alarm_acknowledge(), palette).width());
        let mut widths = vec![rank.width(), when.width()];
        widths.extend(button);
        Self {
            alarm: alarm.clone(),
            mark: Text::new(
                painter,
                mark_of(alarm),
                Face::Body,
                size::TEXT,
                0.0,
                ink_of(alarm, palette),
            ),
            title,
            title_said,
            consequence: consequence_of(alarm, words),
            rank,
            when,
            button,
            placed: flow(&widths, room, PARTS_GAP),
        }
    }

    /// The row the button stands in, where there is one.
    fn button_row(&self) -> Option<usize> {
        self.button.as_ref()?;
        self.placed.last().map(|(_, row)| *row)
    }

    /// Each row's height under the title: a button's where it stands in
    /// it, a line of small type's otherwise.
    fn rows(&self) -> Vec<f32> {
        let count = self.placed.last().map_or(0, |(_, row)| row + 1);
        (0..count)
            .map(|row| {
                if self.button_row() == Some(row) {
                    Minor::height()
                } else {
                    line_height(size::SMALL)
                }
            })
            .collect()
    }

    /// How far a row's baseline lies under its top: the button's word's
    /// where it stands in it.
    fn baseline(&self, row: usize) -> f32 {
        if self.button_row() == Some(row) {
            Minor::baseline()
        } else {
            baseline_in(Face::Body, size::SMALL, line_height(size::SMALL))
        }
    }

    fn height(&self) -> f32 {
        let rows = self.rows();
        #[expect(clippy::cast_precision_loss, reason = "a few lines")]
        let title = line_height(size::TEXT) * self.title.len() as f32;
        #[expect(clippy::cast_precision_loss, reason = "a few rows")]
        let gaps = ROW_GAP * rows.len().saturating_sub(1) as f32;
        title + ROW_GAP + rows.iter().sum::<f32>() + gaps
    }
}

/// Parts laid in rows from the left of `width`, `gap` apart, each where it
/// fits whole and else the first of the next row: each one's left and row.
fn flow(widths: &[f32], width: f32, gap: f32) -> Vec<(f32, usize)> {
    let mut placed = Vec::new();
    let (mut x, mut row) = (0.0, 0);
    for (index, wide) in widths.iter().enumerate() {
        if index > 0 {
            if x + gap + wide > width + 0.01 {
                row += 1;
                x = 0.0;
            } else {
                x += gap;
            }
        }
        placed.push((x, row));
        x += wide;
    }
    placed
}

/// The alarms of an output laid out for its card, in the list's order.
pub(super) fn marked_of(
    painter: &Painter,
    inner: f32,
    alarms: &[Alarm],
    palette: &Palette,
    words: &dyn Words,
) -> Vec<Marked> {
    alarms
        .iter()
        .map(|alarm| Marked::of(painter, inner, alarm, palette, words))
        .collect()
}

/// How tall the alarms stand, one under the other.
pub(super) fn marked_height(marked: &[Marked]) -> f32 {
    #[expect(clippy::cast_precision_loss, reason = "a few alarms")]
    let gaps = ALARM_GAP * marked.len().saturating_sub(1) as f32;
    marked.iter().map(Marked::height).sum::<f32>() + gaps
}

/// The edge of a card whose output has an alarm that holds: the colour of
/// alarm where a high one holds, amber where only another does; nothing
/// where none holds.
pub(super) fn edge_of(alarms: &[Alarm], palette: &Palette) -> Option<Color32> {
    let holding: Vec<&Alarm> = alarms.iter().filter(|alarm| active(alarm)).collect();
    if holding.iter().any(|alarm| alarm.priority == "high") {
        Some(palette.bad)
    } else if holding.is_empty() {
        None
    } else {
        Some(palette.warn)
    }
}

/// Draws the alarms from `at` in `inner`, one under the other, and
/// acknowledges the one whose "Quittieren" was pressed.
#[expect(
    clippy::too_many_arguments,
    reason = "the alarms, their place and the page's state"
)]
pub(super) fn show_marked(
    ui: &Ui,
    id: Id,
    at: Pos2,
    marked: &[Marked],
    acknowledgeable: bool,
    palette: &Palette,
    words: &dyn Words,
    cx: &mut Cx<'_>,
) {
    let painter = ui.painter().clone();
    let text = line_height(size::TEXT);
    let mut y = at.y;
    for (index, each) in marked.iter().enumerate() {
        if index > 0 {
            y += ALARM_GAP;
        }
        let key = id.with(each.alarm.id);
        // The mark, in an em of its own on the title's first line: for the
        // eye alone, the rank says it in words.
        let mark_left = at.x + (size::TEXT - each.mark.width()) / 2.0;
        each.mark.paint_in_line(&painter, pos2(mark_left, y), text);
        crate::shell::access::hidden_on(
            &painter,
            Rect::from_min_size(pos2(at.x, y), vec2(size::TEXT, text)),
        );
        let hang = at.x + MARK_ROOM;
        for line in &each.title {
            line.paint_in_line(&painter, pos2(hang, y), text);
            y += text;
        }
        if let Some(last) = each.title.last() {
            let glyph = explain::glyph(size::TEXT);
            explain::show(
                ui,
                key.with("why"),
                pos2(
                    hang + last.width() + look::SPACE[1],
                    y - text + (text - glyph) / 2.0,
                ),
                size::TEXT,
                &Says::about(words, &each.consequence, &each.title_said),
                palette,
                &mut cx.state.focus,
            );
        }
        y += ROW_GAP;
        let rows = each.rows();
        let mut tops = Vec::with_capacity(rows.len());
        for height in &rows {
            tops.push(y);
            y += height + ROW_GAP;
        }
        y -= ROW_GAP;
        let parts: [Option<&Text>; 2] = [Some(&each.rank), Some(&each.when)];
        for (part, (left, row)) in parts.iter().zip(&each.placed) {
            if let (Some(part), Some(top)) = (part, tops.get(*row)) {
                part.paint_on_baseline(&painter, hang + left, top + each.baseline(*row));
            }
        }
        if let (Some(_), Some((left, row))) = (each.button, each.placed.get(2))
            && let Some(top) = tops.get(*row)
        {
            let mut button = Minor::new(&painter, words.alarm_acknowledge(), palette);
            if !cx.state.messages.busy() && !acknowledgeable {
                button = button.says(words.alarms_locked());
            }
            if button.show(
                ui,
                key.with("acknowledge"),
                pos2(hang + left, *top),
                acknowledgeable,
                palette,
                cx.state,
            ) && acknowledgeable
            {
                cx.state
                    .messages
                    .acknowledge(&[each.alarm.id], &mut cx.state.requests);
            }
        }
    }
}

/// An output in trouble's card laid out in its inner width (`Laid`).
struct Laid {
    /// Who drives it goes under the name: where it does not fit whole
    /// beside the name and the role's tag.
    wraps: bool,
    reason: Vec<Text>,
    since: Option<Text>,
    marked: Vec<Marked>,
}

impl Laid {
    fn of(
        painter: &Painter,
        inner: f32,
        troubled: &Troubled,
        alarms: &[Alarm],
        palette: &Palette,
        words: &dyn Words,
    ) -> Self {
        let mark = if troubled.whole.is_some() {
            look::SPACE[1] + explain::glyph(size::NOTE)
        } else {
            0.0
        };
        // Since when, where the frame says it and no alarm of the output
        // that holds says it already.
        let holds = alarms.iter().any(active);
        let who = Text::new(
            painter,
            &troubled.who,
            Face::Body,
            size::NOTE,
            0.0,
            palette.warn,
        )
        .width();
        let head = head_width(
            painter,
            &troubled.name,
            troubled.role.as_deref(),
            palette,
            words,
        );
        Self {
            wraps: head + SEP + WHO_GAP + who > inner + 0.01,
            reason: wrapped(
                painter,
                &troubled.reason,
                Face::Body,
                size::NOTE,
                palette.ink_dim,
                (inner - mark).max(1.0),
                0.0,
            ),
            since: troubled.since.filter(|_| !holds).map(|since| {
                Text::new(
                    painter,
                    &words.alarm_since(&words.moment(since)),
                    Face::Mono,
                    size::SMALL,
                    0.0,
                    palette.ink_faint,
                )
            }),
            marked: marked_of(painter, inner, alarms, palette, words),
        }
    }

    /// The head line, and the line under it where who drives it goes there.
    fn head(&self) -> f32 {
        if self.wraps {
            look::TARGET + line_height(size::NOTE)
        } else {
            look::TARGET
        }
    }

    fn height(&self) -> f32 {
        #[expect(clippy::cast_precision_loss, reason = "a few lines")]
        let reason = line_height(size::NOTE) * self.reason.len() as f32;
        let since = self
            .since
            .as_ref()
            .map_or(0.0, |_| look::SPACE[0] + line_height(size::SMALL));
        let alarms = if self.marked.is_empty() {
            0.0
        } else {
            ALARMS_TOP + marked_height(&self.marked)
        };
        self.head() + CARD_GAP + reason + since + alarms
    }
}

/// How tall an output in trouble's card comes out at a width.
pub(super) fn height(
    painter: &Painter,
    width: f32,
    troubled: &Troubled,
    alarms: &[Alarm],
    palette: &Palette,
    words: &dyn Words,
) -> f32 {
    let inner = width - 2.0 * (CARD_SIDE + 1.0);
    let laid = Laid::of(painter, inner, troubled, alarms, palette, words);
    2.0 + CARD_TOP + laid.height() + CARD_BOTTOM
}

/// Draws an output in trouble's card in `rect`.
#[expect(
    clippy::too_many_arguments,
    reason = "the card, its output and alarms, and the page's state"
)]
#[expect(
    clippy::too_many_lines,
    reason = "the card's parts in the order they stand"
)]
pub(super) fn show(
    ui: &Ui,
    id: Id,
    rect: Rect,
    troubled: &Troubled,
    alarms: &[Alarm],
    acknowledgeable: bool,
    palette: &Palette,
    words: &dyn Words,
    cx: &mut Cx<'_>,
) {
    let painter = ui.painter().clone();
    // An item of the outputs' list, as a held card is.
    crate::shell::access::item(ui, id.with("item"), rect);
    let response = ui
        .interact(rect, id, Sense::click())
        .on_hover_cursor(CursorIcon::PointingHand);
    let focused = cx.state.focus.stop(ui, &response, Ring::inset(rect, 0.0));
    // Named as a held card's button is, and described by the reason, which
    // the item holds as well: what is the matter is heard on the way to it.
    Told::button(&words.output_opens(&troubled.name))
        .described(&troubled.reason)
        .keeps_texts()
        .on(ui, &response);
    edge(
        ui,
        &painter,
        rect,
        response.hovered(),
        cx.state.focus.visible(focused),
        edge_of(alarms, palette).unwrap_or(palette.warn),
        palette,
    );
    if crate::shell::focus::activated(ui, &response, false) {
        open_row(ui, &troubled.control.id, cx);
    }

    let left = rect.min.x + 1.0 + CARD_SIDE;
    let inner = rect.width() - 2.0 * (1.0 + CARD_SIDE);
    let right = left + inner;
    let top = rect.min.y + 1.0 + CARD_TOP;
    let laid = Laid::of(&painter, inner, troubled, alarms, palette, words);

    // The head line: the name, the role's tag, and who drives it now.
    let (x, baseline) = name_and_role(
        &painter,
        left,
        top,
        &troubled.name,
        troubled.role.as_deref(),
        palette,
        words,
    );
    let note = line_height(size::NOTE);
    let (who_x, who_baseline) = if laid.wraps {
        (
            left,
            top + look::TARGET + baseline_in(Face::Body, size::NOTE, note),
        )
    } else {
        dot_after(&painter, x, baseline, palette);
        (x + SEP + WHO_GAP, baseline)
    };
    Clipped::new(
        &painter,
        &troubled.who,
        Face::Body,
        size::NOTE,
        0.0,
        palette.warn,
        (right - who_x).max(0.0),
    )
    .show(
        ui,
        id.with("who"),
        who_x,
        who_baseline,
        note,
        palette,
        cx.state,
    );

    // The reason's first sentence, the mark with the whole of it at its end.
    let mut y = top + laid.head() + CARD_GAP;
    for line in &laid.reason {
        line.paint_in_line(&painter, pos2(left, y), note);
        y += note;
    }
    if let (Some(whole), Some(last)) = (&troubled.whole, laid.reason.last()) {
        let glyph = explain::glyph(size::NOTE);
        explain::show(
            ui,
            id.with("why"),
            pos2(
                left + last.width() + look::SPACE[1],
                y - note + (note - glyph) / 2.0,
            ),
            size::NOTE,
            &Says::about(words, whole, &troubled.name),
            palette,
            &mut cx.state.focus,
        );
    }
    if let Some(since) = &laid.since {
        y += look::SPACE[0];
        since.paint_in_line(&painter, pos2(left, y), line_height(size::SMALL));
        y += line_height(size::SMALL);
    }
    if !laid.marked.is_empty() {
        show_marked(
            ui,
            id.with("alarms"),
            pos2(left, y + ALARMS_TOP),
            &laid.marked,
            acknowledgeable,
            palette,
            words,
            cx,
        );
    }
}

#[cfg(test)]
mod tests {
    //! How an alarm's row under its title wraps, and which colour a card's
    //! edge takes.

    use super::*;
    use crate::alarms::tests::an_alarm;

    /// "puts each part where it fits whole, else first on the next row".
    #[test]
    fn puts_each_part_where_it_fits_whole_else_first_on_the_next_row() {
        assert_eq!(
            flow(&[30.0, 80.0, 70.0], 190.0, 8.0),
            [(0.0, 0), (38.0, 0), (0.0, 1)]
        );
        assert_eq!(
            flow(&[30.0, 80.0, 70.0], 196.0, 8.0),
            [(0.0, 0), (38.0, 0), (126.0, 0)]
        );
        assert_eq!(flow(&[30.0, 80.0], 118.0, 8.0), [(0.0, 0), (38.0, 0)]);
        assert_eq!(flow(&[300.0, 10.0], 200.0, 8.0), [(0.0, 0), (0.0, 1)]);
        assert_eq!(flow(&[], 200.0, 8.0), Vec::<(f32, usize)>::new());
    }

    /// "edges a card in the colour of the most urgent alarm that holds".
    #[test]
    fn edges_a_card_in_the_colour_of_the_most_urgent_alarm_that_holds() {
        let palette = look::DARK;
        let alarm = |priority: &str, state: &str| an_alarm(1, "fan_stopped", priority, state, 0);
        assert_eq!(edge_of(&[], &palette), None);
        assert_eq!(
            edge_of(&[alarm("medium", "active_unacknowledged")], &palette),
            Some(palette.warn)
        );
        assert_eq!(
            edge_of(
                &[
                    alarm("medium", "active_unacknowledged"),
                    alarm("high", "active_acknowledged"),
                ],
                &palette
            ),
            Some(palette.bad)
        );
        // Over: the check says it, the edge is the card's own.
        assert_eq!(
            edge_of(&[alarm("high", "cleared_unacknowledged")], &palette),
            None
        );
    }
}
