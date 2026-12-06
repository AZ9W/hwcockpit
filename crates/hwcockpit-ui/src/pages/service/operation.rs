// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! How Windows keeps the service: the card "Betrieb" of its page
//! (ADR-0129): the start type as a setting, the
//! account, the process, the program's file, when that file was written,
//! and which build the service is (ADR-0128).
//!
//! **Two sources, and the card says which is which.** Everything down to
//! the file's date is Windows' answer about the installed service, and
//! stands there while the service is stopped; the build is the service's
//! own word (`system.info`, kept across an outage), so it is the build of
//! whatever answers this window, and where that is not the installed
//! service a sentence under it says so.
//!
//! **The start type acts on its own change**: one value to pick, and
//! Windows asks before anything happens. "Deaktiviert" is asked about first
//! (`crate::stopping`), and the answer sets it.
//!
//! Measured on 2026-10-31: the row of the start
//! type 221.03 px under the head, its list 300 by 31; the facts under a
//! hairline, padded 6, 14 and 12; the three short rows abreast in columns
//! of 138.83 with 18 between them, 44.52 high; the program's row 7 lower
//! under a hairline, its path and the button under it 52.30; the build's
//! row likewise, its name and how it compares 38.69.

#![expect(
    clippy::indexing_slicing,
    reason = "indexes from before the lint; replaced by `get` and iterators when this file is next worked on"
)]
use egui::{Id, Pos2, Rect, Ui, pos2, vec2};
use hwcockpit_ipc::SystemInfo;

use super::standing::{Asked, Standing, facts_of};
use crate::builds::{Named, compare, day_of};
use crate::components::field;
use crate::components::minor::Minor;
use crate::components::select::{self, Look, Select};
use crate::components::settings_row::{self, Hint, Words as RowWords};
use crate::look::{Palette, SPACE, size};
use crate::service::{ProgramBuild, ServiceStartType};
use crate::shell::icons::{self, Icon};
use crate::shell::text::{Face, Text, baseline_in, line_height, wrapped};
use crate::shell::{State, snapped};
use crate::words::Words;

/// The start types the list offers to set, in Windows' own order.
const SETTABLE: [ServiceStartType; 3] = [
    ServiceStartType::Automatic,
    ServiceStartType::Manual,
    ServiceStartType::Disabled,
];

/// The short rows' least column and the gap between them.
const SHORT_LEAST: f32 = 130.0;
const SHORT_GAP: f32 = 18.0;

/// The gap between two lists of rows.
const LISTS_GAP: f32 = 7.0;

/// What the card is handed.
pub(super) struct Operation<'a> {
    pub(super) asked: &'a Asked,
    pub(super) standing: Standing,
    pub(super) info: Option<&'a SystemInfo>,
    pub(super) mine: Option<&'a ProgramBuild>,
    pub(super) storing: Option<ServiceStartType>,
}

/// What the card asks for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Pressed {
    /// A start type picked, to be set.
    StartType(ServiceStartType),
    /// "Deaktiviert" picked: its question first.
    Disable,
    /// The program's path, to the clipboard.
    Copy(String),
}

/// A commit's day in the reader's form, where it has one.
fn day_said(committed: &str, words: &dyn Words) -> Option<String> {
    day_of(committed).map(|(year, month, day)| words.calendar_date(year, month, day))
}

/// What the build's row says (`build`): the service's build by name, how it
/// stands against this window's, and whether that is a finding.
pub(super) fn build_said(
    info: Option<&SystemInfo>,
    mine: Option<&ProgramBuild>,
    words: &dyn Words,
) -> (Option<String>, String, bool) {
    let Some(info) = info else {
        return (None, words.service_build_unheard().to_owned(), false);
    };
    let Some(theirs) = &info.build else {
        return (
            Some(info.service.clone()),
            words.service_build_unsaid().to_owned(),
            false,
        );
    };
    let compared = compare(
        Some(Named {
            commit: &theirs.commit,
            committed: &theirs.committed,
        }),
        mine.map(|mine| Named {
            commit: &mine.commit,
            committed: &mine.committed,
        }),
    );
    let mine_named = mine.map_or_else(String::new, |mine| {
        words.build_named(
            &mine.version,
            &mine.commit,
            day_said(&mine.committed, words).as_deref(),
        )
    });
    (
        Some(words.build_named(
            &info.service,
            &theirs.commit,
            day_said(&theirs.committed, words).as_deref(),
        )),
        words.build_compared(compared, &mine_named),
        // Older or newer is a finding: the two programs are meant to be one
        // build (ADR-0128).
        matches!(
            compared,
            crate::builds::Compared::Older | crate::builds::Compared::Newer
        ),
    )
}

/// Draws the card from `left` and `top`, `width` wide - its ground and edge
/// are the caller's -; says how tall its content came out and what was
/// asked for.
#[expect(
    clippy::too_many_arguments,
    clippy::too_many_lines,
    reason = "the card's parts in the document's order, and the frame's state"
)]
pub(super) fn show(
    ui: &Ui,
    id: Id,
    left: f32,
    top: f32,
    width: f32,
    operation: &Operation<'_>,
    palette: &Palette,
    state: &mut State,
) -> (f32, Option<Pressed>) {
    let speech = state.speech;
    let words: &dyn Words = &*speech;
    let band = crate::components::panel::ground(ui);
    let (_, head_bottom) = super::head_name(ui, left, top, words.service_operation(), palette);
    crate::components::panel::head(
        ui,
        Some(band),
        left + 1.0,
        width - 2.0,
        top + 1.0,
        head_bottom,
        palette,
    );
    let facts = facts_of(operation.asked);
    let mut pressed = None;

    // The start type: what is on its way, or what is in force, or nothing
    // while Windows has not said (`shown`); refused where there is nothing to
    // set from (`refused`).
    let refused = match operation.asked {
        Asked::Asking => Some(words.service_asking()),
        Asked::Failed => Some(words.service_facts_failed()),
        Asked::Answered { facts: None, .. } => Some(words.start_type_no_service()),
        Asked::Answered { .. } => None,
    };
    let in_force = facts.map(|facts| facts.start_type);
    let mut offered: Vec<ServiceStartType> = SETTABLE.to_vec();
    if in_force == Some(ServiceStartType::Other) {
        offered.push(ServiceStartType::Other);
    }
    let offered_names: Vec<String> = offered
        .iter()
        .map(|offer| words.start_type_name(offer.word().unwrap_or("other")))
        .collect();
    let shown = operation.storing.or(in_force);
    let chosen = shown
        .and_then(|shown| offered.iter().position(|offer| *offer == shown))
        .unwrap_or(offered_names.len());
    let hints = [
        Hint::of(words.start_type_hint()),
        Hint::of(words.start_type_fault()),
        Hint::of(words.start_type_reinstall()),
    ];
    let row = settings_row::lay(
        ui,
        left + 1.0,
        head_bottom + 1.0,
        width - 2.0,
        true,
        &RowWords {
            label: words.start_type(),
            tag: None,
            about: &hints,
            below: refused,
            more: 0.0,
        },
        select::SETTINGS_HEIGHT,
        palette,
    );
    settings_row::paint(ui, &row, palette);
    let list = Rect::from_min_size(
        row.control.min,
        vec2(row.control.width(), select::SETTINGS_HEIGHT),
    );
    let picked = select::show_kept_as(
        ui,
        id.with("start type"),
        list,
        &Select {
            names: &offered_names,
            chosen,
            enabled: refused.is_none(),
            groups: &[],
        },
        palette,
        &mut state.focus,
        Look {
            font: size::BODY,
            behind: Some(palette.bg_panel),
        },
    );
    // The list is named by its label, and points at its
    // three hints, the page's sentence that Windows will ask, and the
    // refusal where there is one (`described`).
    crate::shell::access::named(ui, id.with("start type"), words.start_type());
    crate::shell::access::pointed(
        ui,
        id.with("start type"),
        false,
        &hints
            .iter()
            .map(|hint| hint.says.to_owned())
            .chain(std::iter::once(words.elevation_why().to_owned()))
            .chain(refused.map(str::to_owned))
            .collect::<Vec<_>>(),
    );
    // A pick of what is in force, or one made while a change is under way,
    // asks for nothing; "Deaktiviert" raises its question first
    // (`Question::Disable`), the others are set at once.
    if let Some(picked) = picked.and_then(|at| offered.get(at).copied())
        && picked != ServiceStartType::Other
        && Some(picked) != in_force
        && operation.storing.is_none()
    {
        pressed = Some(if picked == ServiceStartType::Disabled {
            Pressed::Disable
        } else {
            Pressed::StartType(picked)
        });
    }
    let mut y = head_bottom + 1.0 + row.height;

    // The facts, under a hairline.
    ui.painter().rect_filled(
        snapped(
            ui,
            Rect::from_min_size(pos2(left + 1.0, y), vec2(width - 2.0, 1.0)),
        ),
        0.0,
        palette.line_soft,
    );
    let inner_left = left + 1.0 + SPACE[6];
    let inner = width - 2.0 - 2.0 * SPACE[6];
    y += 1.0 + SPACE[2];
    let caps = line_height(size::CAPS);
    let body = line_height(size::BODY);
    let mono_baseline = baseline_in(Face::Mono, size::BODY, body);
    if let Some(facts) = facts {
        // The three short ones abreast where the card has the room, each at
        // least 130 px or the whole width.
        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "a handful of columns"
        )]
        let fit = (((inner + SHORT_GAP) / (SHORT_LEAST + SHORT_GAP)).floor() as usize).clamp(1, 3);
        #[expect(clippy::cast_precision_loss, reason = "a handful of columns")]
        let column = (inner - SHORT_GAP * (fit - 1) as f32) / fit as f32;
        let installed = facts
            .written
            .map(|written| words.calendar_day(written.saturating_mul(1000)));
        let pid = facts.process.map(|pid| words.service_pid(pid));
        let shorts: [(&str, Option<&str>, Option<&str>); 3] = [
            (words.service_account(), Some(facts.account.as_str()), None),
            (words.service_process(), pid.as_deref(), None),
            (
                words.service_installed(),
                installed.as_deref(),
                Some(words.service_installed_why()),
            ),
        ];
        let mut row_top = y;
        let mut row_height: f32 = 0.0;
        for (at, (label, value, says)) in shorts.iter().enumerate() {
            let place = at % fit;
            if place == 0 && at > 0 {
                row_top += row_height;
                row_height = 0.0;
            }
            #[expect(clippy::cast_precision_loss, reason = "a handful of columns")]
            let x = inner_left + place as f32 * (column + SHORT_GAP);
            let laid = field::lay(x, row_top, column, &[body]);
            field::paint(ui, &laid, &[label], palette);
            let value_at = laid.values[0];
            let tall = if let Some(value) = value {
                let lines = field::text_lines(ui.painter(), value, column, palette);
                field::show_text(
                    ui,
                    id.with(("short", at)),
                    &lines,
                    value_at,
                    column,
                    *says,
                    palette,
                    state,
                );
                field::text_height(&lines, *says)
            } else {
                missing(ui, value_at, mono_baseline, palette);
                body
            };
            row_height = row_height.max(SPACE[2] + caps + SPACE[0] + tall);
        }
        y = row_top + row_height;

        // The program, its path to copy (`CopyText`): the button beside the
        // path where it fits, under it otherwise.
        y += LISTS_GAP;
        rule(ui, inner_left, y, inner, palette);
        y += 1.0;
        let path = Text::new(
            ui.painter(),
            &facts.program,
            Face::Mono,
            size::BODY,
            0.0,
            palette.ink,
        );
        let button = Minor::new(ui.painter(), words.info_copy_path(), palette);
        let beside = path.width() + SPACE[3] + button.width() <= inner + 0.01;
        let value = if beside {
            Minor::height().max(body)
        } else {
            body + SPACE[3] + Minor::height()
        };
        let laid = field::lay(inner_left, y, inner, &[value]);
        field::paint(ui, &laid, &[words.service_program()], palette);
        let at = laid.values[0];
        let button_at = if beside {
            // On the path's baseline.
            let baseline = at.y + mono_baseline.max(Minor::baseline());
            path.paint_on_baseline(ui.painter(), at.x, baseline);
            pos2(at.x + path.width() + SPACE[3], baseline - Minor::baseline())
        } else {
            path.paint_in_line(ui.painter(), at, body);
            pos2(at.x, at.y + body + SPACE[3])
        };
        if button.show(ui, id.with("copy"), button_at, true, palette, state) {
            pressed = Some(Pressed::Copy(facts.program.clone()));
        }
        y = laid.values[0].y + value;
    }

    // The build, always: the service names it, not Windows.
    let (named, says, differs) = build_said(operation.info, operation.mine, words);
    let answers = (operation.standing == Standing::Console && operation.info.is_some())
        .then(|| words.service_build_answers());
    if facts.is_some() {
        y += LISTS_GAP;
        rule(ui, inner_left, y, inner, palette);
        y += 1.0;
    }
    let text = line_height(size::TEXT);
    let ident = named.as_deref().map(|named| {
        wrapped(
            ui.painter(),
            named,
            Face::Mono,
            size::BODY,
            palette.ink,
            inner,
            0.0,
        )
    });
    let ink = if differs {
        palette.warn
    } else {
        palette.ink_dim
    };
    let lead = if differs { size::TEXT + space(ui) } else { 0.0 };
    let verdict = wrapped(
        ui.painter(),
        &says,
        Face::Body,
        size::TEXT,
        ink,
        inner,
        lead,
    );
    let answered = answers.map(|answers| {
        wrapped(
            ui.painter(),
            answers,
            Face::Body,
            size::TEXT,
            palette.ink_dim,
            inner,
            0.0,
        )
    });
    #[expect(clippy::cast_precision_loss, reason = "a few lines")]
    let value = ident
        .as_ref()
        .map_or(0.0, |lines| body * lines.len() as f32 + 1.0)
        + text * verdict.len() as f32
        + answered
            .as_ref()
            .map_or(0.0, |lines| 1.0 + text * lines.len() as f32);
    let laid = field::lay(inner_left, y, inner, &[value]);
    field::paint(ui, &laid, &[words.service_build()], palette);
    let mut at = laid.values[0].y;
    if let Some(lines) = &ident {
        at = super::lines_at(ui, lines, inner_left, at, body) + 1.0;
    }
    if differs {
        let baseline = at + baseline_in(Face::Body, size::TEXT, text);
        icons::paint(
            ui,
            Icon::Warning,
            Rect::from_min_size(
                pos2(inner_left, baseline + 0.14 * size::TEXT - size::TEXT),
                vec2(size::TEXT, size::TEXT),
            ),
            palette.warn,
        );
    }
    for (place, line) in verdict.iter().enumerate() {
        let x = if place == 0 {
            inner_left + lead
        } else {
            inner_left
        };
        line.paint_in_line(ui.painter(), pos2(x, at), text);
        at += text;
    }
    if let Some(lines) = &answered {
        at = super::lines_at(ui, lines, inner_left, at + 1.0, text);
    }
    y = at;
    (y + SPACE[5] + 1.0 - top, pressed)
}

/// The width of a space in the type of a sentence, between an inline mark
/// and its words.
fn space(ui: &Ui) -> f32 {
    Text::new(
        ui.painter(),
        " ",
        Face::Body,
        size::TEXT,
        0.0,
        egui::Color32::PLACEHOLDER,
    )
    .width()
}

/// The hairline between two lists of rows.
fn rule(ui: &Ui, left: f32, top: f32, width: f32, palette: &Palette) {
    ui.painter().rect_filled(
        snapped(ui, Rect::from_min_size(pos2(left, top), vec2(width, 1.0))),
        0.0,
        palette.line_soft,
    );
}

/// The dash where Windows names nothing (`missing="–"`): in the body's face
/// at `size::TEXT`, in the ink of a note, on the line the value would
/// stand on.
fn missing(ui: &Ui, at: Pos2, baseline: f32, palette: &Palette) {
    Text::new(
        ui.painter(),
        "–",
        Face::Body,
        size::TEXT,
        0.0,
        palette.ink_faint,
    )
    .paint_on_baseline(ui.painter(), at.x, at.y + baseline);
}
