// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Importing a configuration from a file (F-041, ADR-0023).
//!
//! Two dialogs, one after the other, drawn once for the window so that an
//! import started from the palette goes on whatever page is open. First an
//! alert dialog of the shell, 520 px wide: what the file holds and what the
//! import will do to this machine, or why the file cannot be imported - nothing
//! is stored while it stands. An alert, because it asks before the largest
//! change there is: a press beside it is no answer, and the keyboard starts on
//! the answer that changes nothing. Then, once the service has stored the file,
//! the curve editor's own question (`apply.rs`) in its own words: the whole
//! configuration is new, and it counts what came in.
//!
//! The summary: the file's name in the mono face, its profiles, the one it puts
//! in force, its curves, its custom sensors and its outputs, label beside
//! value; the warning that it replaces everything; the outputs it names that
//! this machine has not got; the level of the log that stays where this session
//! may not change it (C1); and last, just over the buttons, why the service did
//! not take it. Why a file cannot be imported, or was not taken: the sentence,
//! every issue in the window's language with where it is in words, and the
//! service's or the parser's English folded under "Technische Details"
//! (`said.rs`).
//!
//! What it shows and does is the transfer's (`transfer.rs`); this draws it.
//!
//! On a window shorter than the dialog the body gives way alone, scrolled in
//! its box, while the heading and the buttons stand
//! (`shell::open_with_body`); a refusal is brought whole into sight as it
//! appears.
//!
//! To a screen reader (`shell/access.rs`) the dialog is described by its lede
//! or by the sentence that the file could not be read, and a refusal is an
//! alert as it appears.

use egui::{Id, Rect, Ui, pos2, vec2};
use hwcockpit_config::LogLevel;
use hwcockpit_ipc::Right;

use super::apply::{self, Answer, Question};
use super::said::{self, Details, Edge, Inline, Issues};
use super::shell::{self, Action, GAP, Spec};
use crate::bridge::{Failure, FailureCode};
use crate::contents::contents_of;
use crate::look::{Palette, SPACE, size};
use crate::model::Model;
use crate::shell::State;
use crate::shell::icons::Icon;
use crate::shell::text::{Face, Text, line_height, wrapped};
use crate::words::Words;

/// How wide the dialog is.
const WIDTH: f32 = 520.0;

/// The facts' gaps: 4 px between the rows, 16 px between the columns.
const FACT_ROW_GAP: f32 = SPACE[1];
const FACT_COLUMN_GAP: f32 = SPACE[7];

/// The gap inside a banner of more than one part (6 px), and the list of
/// absent outputs: 2 px apart, 18 px in, and what each is called 8 px after
/// its identifier.
const BANNER_GAP: f32 = SPACE[2];
const ABSENT_GAP: f32 = SPACE[0];
const LIST_INDENT: f32 = 18.0;
const NAMED_GAP: f32 = SPACE[3];

/// The room over the foot beyond the shell's gap.
const FOOT_ABOVE: f32 = SPACE[2];

/// Whether trying again cannot help: the service said no to the file
/// itself, or to this session (`final`).
fn is_final(refusal: Option<&Failure>) -> bool {
    refusal.is_some_and(|failure| {
        matches!(
            failure.code,
            FailureCode::ValidationFailed
                | FailureCode::UnsupportedVersion
                | FailureCode::Unauthorized
        )
    })
}

/// The level of the log in force - the default where the configuration
/// names none -, none until the configuration has been read (`current`).
fn current_level(model: &Model) -> Option<LogLevel> {
    super::bench::stored(model).map(|config| config.general.log_level.unwrap_or_default())
}

/// Whether this session holds the right "Verwalten".
fn can_manage(model: &Model) -> bool {
    model
        .connection
        .as_ref()
        .is_some_and(|connection| connection.rights.contains(&Right::Manage))
}

/// One part of the dialog's body, measured before it is drawn.
enum Part {
    /// A paragraph, plain or with its glyph.
    Para(Inline),
    /// The facts, label beside value.
    Facts(Vec<(Text, Vec<Text>)>, f32),
    /// A banner of parts, 6 px apart.
    Banner(Edge, Vec<Part>),
    /// The outputs the file names that this machine has not got.
    Absent(Vec<(Text, Option<Text>)>),
    /// The issues of a refusal, and the English folded under them.
    Issues(Issues),
    Details(Details),
}

impl Part {
    fn height(&self) -> f32 {
        match self {
            Self::Para(para) => para.height(),
            Self::Facts(rows, _) => {
                let line = line_height(size::BODY);
                #[expect(clippy::cast_precision_loss, reason = "a few lines")]
                let lines: f32 = rows
                    .iter()
                    .map(|(_, value)| value.len().max(1) as f32 * line)
                    .sum();
                lines + crate::shell::gaps(rows.len(), FACT_ROW_GAP)
            }
            Self::Banner(_, parts) => said::banner_height(stacked(parts, BANNER_GAP)),
            Self::Absent(rows) => {
                #[expect(clippy::cast_precision_loss, reason = "a few outputs")]
                let count = rows.len() as f32;
                count * line_height(size::BODY) + crate::shell::gaps(rows.len(), ABSENT_GAP)
            }
            Self::Issues(issues) => issues.height(),
            Self::Details(details) => details.height(),
        }
    }

    /// Draws it from `at`, `width` wide.
    fn show(&self, ui: &Ui, at: egui::Pos2, width: f32, palette: &Palette, state: &mut State) {
        let painter = ui.painter();
        match self {
            Self::Para(para) => {
                para.paint(ui, painter, at);
            }
            Self::Facts(rows, labels) => {
                let line = line_height(size::BODY);
                let mut y = at.y;
                for (label, value) in rows {
                    label.paint_in_line(painter, pos2(at.x, y), line);
                    for text in value {
                        text.paint_in_line(painter, pos2(at.x + labels + FACT_COLUMN_GAP, y), line);
                        y += line;
                    }
                    y += FACT_ROW_GAP;
                }
            }
            Self::Banner(edge, parts) => {
                let inner = stacked(parts, BANNER_GAP);
                let inside = said::banner(ui, at.x, at.y, width, inner, *edge, palette);
                let room = said::banner_room(width);
                let mut y = inside.y;
                for part in parts {
                    part.show(ui, pos2(inside.x, y), room, palette, state);
                    y += part.height() + BANNER_GAP;
                }
            }
            Self::Absent(rows) => {
                let line = line_height(size::BODY);
                let mut y = at.y;
                for (id, name) in rows {
                    id.paint_in_line(painter, pos2(at.x + LIST_INDENT, y), line);
                    if let Some(name) = name {
                        name.paint_in_line(
                            painter,
                            pos2(at.x + LIST_INDENT + id.width() + NAMED_GAP, y),
                            line,
                        );
                    }
                    y += line + ABSENT_GAP;
                }
            }
            Self::Issues(issues) => issues.paint(painter, at),
            Self::Details(details) => details.show(ui, at, width, palette, &mut state.focus),
        }
    }
}

/// How tall parts stand one under the other, `gap` apart.
fn stacked(parts: &[Part], gap: f32) -> f32 {
    parts.iter().map(Part::height).sum::<f32>() + crate::shell::gaps(parts.len(), gap)
}

/// Why a file cannot be imported, or why the service did not take it - the
/// sentence, and under it what came with the code (`why`): the issues in
/// the window's language with their places, the parser's or the service's
/// English folded away.
#[expect(
    clippy::too_many_arguments,
    reason = "the failure, its sentence, the document its places are read off, and the frame's state"
)]
fn why(
    ui: &Ui,
    id: Id,
    failure: &Failure,
    sentence: &str,
    config: Option<&hwcockpit_config::Config>,
    width: f32,
    palette: &Palette,
    state: &State,
) -> Vec<Part> {
    let painter = ui.painter();
    let locale = state.speech.locale();
    let mut parts = vec![Part::Para(Inline::new(
        painter,
        None,
        sentence,
        Face::Body,
        size::BODY,
        palette.ink,
        width,
    ))];
    match failure.code {
        FailureCode::NotJson => {
            if let Some(said) = said::parser_said(failure) {
                parts.push(Part::Details(Details::new(
                    ui,
                    id.with("details"),
                    &[(None, said)],
                    width,
                    locale,
                    palette,
                )));
            }
        }
        FailureCode::ValidationFailed => {
            let issues = said::issues_of(failure);
            parts.push(Part::Issues(Issues::of(
                painter,
                failure,
                config,
                LIST_INDENT,
                width,
                locale,
                palette,
            )));
            if !issues.is_empty() {
                let lines: Vec<(Option<String>, String)> = issues
                    .into_iter()
                    .map(|issue| (Some(issue.path), issue.message))
                    .collect();
                parts.push(Part::Details(Details::new(
                    ui,
                    id.with("details"),
                    &lines,
                    width,
                    locale,
                    palette,
                )));
            }
        }
        _ => {}
    }
    parts
}

/// Draws the summary or why there is none while the transfer asks, and the
/// question after an import while that stands; carries out what was
/// pressed in either.
#[expect(
    clippy::too_many_lines,
    reason = "the dialog's parts in the document's order"
)]
pub(crate) fn show(ui: &Ui, model: &Model, palette: &Palette, state: &mut State) {
    question(ui, palette, state);
    if !state.transfer.asking() {
        return;
    }
    let id = Id::NULL.with("import dialog");
    let speech = state.speech;
    let words: &dyn Words = &*speech;
    let measure = ui.painter().clone();
    let screen = ui.ctx().content_rect();
    let (_, width) = shell::widths(screen, WIDTH);
    let room = said::banner_room(width);
    let storing = state.transfer.storing;

    let mut parts: Vec<Part> = Vec::new();
    let summary = state.transfer.opened.clone();
    if let Some(opened) = &summary {
        // Against the controls this machine reports now: a layout that
        // arrives while the summary is open corrects the list of absent ones.
        let present: Option<Vec<String>> = model.layout.as_ref().map(|layout| {
            layout
                .controls
                .iter()
                .map(|control| control.id.clone())
                .collect()
        });
        let contents = contents_of(&opened.config, present.as_deref());
        parts.push(Part::Para(Inline::new(
            &measure,
            None,
            words.import_lede(),
            Face::Body,
            size::BODY,
            palette.ink_dim,
            width,
        )));
        let none = words.none_of_them();
        let counted = |count: usize| {
            if count > 0 {
                count.to_string()
            } else {
                none.to_owned()
            }
        };
        let facts: Vec<(&str, String, Face)> = vec![
            (words.import_file(), opened.file.clone(), Face::Mono),
            (
                words.import_profiles(),
                if contents.profiles.is_empty() {
                    none.to_owned()
                } else {
                    contents.profiles.join(", ")
                },
                Face::Body,
            ),
            (
                words.import_active(),
                contents
                    .active
                    .clone()
                    .unwrap_or_else(|| words.no_active_profile().to_owned()),
                Face::Body,
            ),
            (words.curves_heading(), counted(contents.curves), Face::Body),
            (words.custom_sensors(), counted(contents.custom), Face::Body),
            (
                words.import_controls(),
                words.controls_held(contents.configured, contents.calibrated),
                Face::Body,
            ),
        ];
        let labels: Vec<Text> = facts
            .iter()
            .map(|(label, _, _)| {
                Text::new(
                    &measure,
                    label,
                    Face::Body,
                    size::BODY,
                    0.0,
                    palette.ink_faint,
                )
            })
            .collect();
        let label_width = labels.iter().map(Text::width).fold(0.0, f32::max);
        let value_room = width - label_width - FACT_COLUMN_GAP;
        let rows = labels
            .into_iter()
            .zip(facts)
            .map(|(label, (_, value, face))| {
                (
                    label,
                    wrapped(
                        &measure,
                        &value,
                        face,
                        size::BODY,
                        palette.ink,
                        value_room,
                        0.0,
                    ),
                )
            })
            .collect();
        parts.push(Part::Facts(rows, label_width));
        parts.push(Part::Banner(
            Edge::Warn,
            vec![Part::Para(Inline::new(
                &measure,
                Some((Icon::Warning, palette.warn)),
                words.import_replaces(),
                Face::Body,
                size::BODY,
                palette.ink,
                room,
            ))],
        ));
        if let Some(absent) = contents.absent.as_ref().filter(|absent| !absent.is_empty()) {
            let rows = absent
                .iter()
                .map(|control| {
                    (
                        Text::new(
                            &measure,
                            &control.id,
                            Face::Mono,
                            size::BODY,
                            0.0,
                            palette.ink,
                        ),
                        control.name.as_ref().map(|name| {
                            Text::new(&measure, name, Face::Body, size::BODY, 0.0, palette.ink_dim)
                        }),
                    )
                })
                .collect();
            parts.push(Part::Banner(
                Edge::Plain,
                vec![
                    Part::Para(Inline::new(
                        &measure,
                        Some((Icon::Absent, palette.ink_faint)),
                        &words.absent_controls(absent.len()),
                        Face::Body,
                        size::BODY,
                        palette.ink,
                        room,
                    )),
                    Part::Absent(rows),
                    Part::Para(Inline::new(
                        &measure,
                        None,
                        words.absent_why(absent.len()),
                        Face::Body,
                        size::TEXT,
                        palette.ink_dim,
                        room,
                    )),
                ],
            ));
        }
        if let Some(current) = current_level(model)
            && contents.log_level != current
            && !can_manage(model)
        {
            parts.push(Part::Banner(
                Edge::Plain,
                vec![Part::Para(Inline::new(
                    &measure,
                    Some((Icon::Shield, palette.ink_faint)),
                    &words.log_level_stays(contents.log_level, current),
                    Face::Body,
                    size::BODY,
                    palette.ink,
                    room,
                ))],
            ));
        }
        if let Some(refusal) = &state.transfer.refusal {
            let mut inside = vec![Part::Para(Inline::new(
                &measure,
                Some((Icon::Failed, palette.bad)),
                words.not_imported(),
                Face::Semibold,
                size::BODY,
                palette.ink,
                room,
            ))];
            inside.extend(why(
                ui,
                id.with("refusal"),
                refusal,
                &words.import_refusal(&refusal.code.to_string(), refusal.data.as_ref()),
                Some(&opened.config),
                room,
                palette,
                state,
            ));
            parts.push(Part::Banner(Edge::Bad, inside));
        }
    } else if let Some(unreadable) = &state.transfer.unreadable {
        parts.push(Part::Para(Inline::new(
            &measure,
            Some((Icon::Failed, palette.bad)),
            words.import_unreadable(),
            Face::Body,
            size::BODY,
            palette.ink_dim,
            width,
        )));
        parts.extend(why(
            ui,
            id.with("unreadable"),
            unreadable,
            &words.unreadable_why(&unreadable.code.to_string(), unreadable.data.as_ref()),
            None,
            width,
            palette,
            state,
        ));
    }
    // The heading over the body and the buttons under it keep their height;
    // the body gives way.
    let (dialog, mut body) = shell::open_with_body(
        ui,
        id,
        Spec {
            width: WIDTH,
            alert: true,
            fractional: false,
        },
        line_height(size::HEAD) + GAP,
        stacked(&parts, GAP),
        GAP + FOOT_ABOVE + shell::action_height(),
        palette,
        &mut state.focus,
    );
    let left = dialog.inner.min.x;
    let _ = dialog.heading(words.import_title(), palette);
    // Described by its lede, or by the sentence that it could not be read
    // (`AlertDialog.Description`).
    if state.transfer.unreadable.is_some() && state.transfer.opened.is_none() {
        dialog.describe(words.import_unreadable());
    } else {
        dialog.describe(words.import_lede());
    }
    let mut y = body.top;
    let mut last = None;
    for part in &parts {
        part.show(&body.ui, pos2(left, y), width, palette, state);
        last = Some(Rect::from_min_size(
            pos2(left, y),
            vec2(width, part.height()),
        ));
        y += part.height() + GAP;
    }
    // The refusal, last and just over the button that was pressed, brought
    // whole into sight as it appears: the summary above it may have
    // scrolled it out (`seen`).
    let refused = summary.is_some() && state.transfer.refusal.is_some();
    let seen = id.with("refusal seen");
    if refused != ui.data(|data| data.get_temp::<bool>(seen).unwrap_or(false)) {
        ui.data_mut(|data| data.insert_temp(seen, refused));
        if refused && let Some(rect) = last {
            body.reveal(rect);
            ui.ctx().request_repaint();
        }
    }
    let y = body.end(&mut state.focus) + GAP + FOOT_ABOVE;

    // The foot: the answer that changes nothing first, where the keyboard
    // starts; the import refused while the file is on its way and where
    // trying again cannot help.
    let cancel = id.with("cancel");
    state.focus.trap_land(cancel);
    let pressed = if summary.is_some() {
        let held = storing || is_final(state.transfer.refusal.as_ref());
        dialog.foot(
            y,
            &[
                (
                    cancel,
                    Action::plain(words.cancel()).refusing(storing, false),
                ),
                (
                    id.with("import"),
                    Action::primary(if storing {
                        words.importing()
                    } else {
                        words.import_confirm()
                    })
                    .refusing(held, storing),
                ),
            ],
            palette,
            &mut state.focus,
        )
    } else {
        dialog
            .foot(
                y,
                &[(cancel, Action::plain(words.close()))],
                palette,
                &mut state.focus,
            )
            .map(|_| 0)
    };
    match pressed {
        Some(0) => state.transfer.cancel(),
        Some(_) => state.transfer.confirm(&mut state.requests),
        None if dialog.let_go(&state.focus) => state.transfer.cancel(),
        None => {}
    }
}

/// The question after an import, in its own words (`import_kept`,
/// `import_kept_body`): the whole configuration is new, and it counts what
/// came in.
fn question(ui: &Ui, palette: &Palette, state: &mut State) {
    if !state.transfer.confirming {
        return;
    }
    let speech = state.speech;
    let words: &dyn Words = &*speech;
    let body = state
        .transfer
        .brought
        .as_ref()
        .map(|brought| {
            words.import_kept_body(
                brought.profiles.len(),
                brought.curves,
                brought.custom,
                brought.active.as_deref(),
            )
        })
        .unwrap_or_default();
    let asked = Question {
        heading: words.import_kept(),
        body: &body,
        confirm: words.keep(),
        cancel: words.take_back(),
    };
    match apply::show(ui, Id::NULL.with("import kept"), &asked, palette, state) {
        Some(Answer::Keep) => {
            let now = state.now;
            state.transfer.keep(&mut state.toasts, now, &*speech);
        }
        Some(Answer::Revert) => state.transfer.revert(&mut state.requests),
        None => {}
    }
}

#[cfg(test)]
mod tests {
    //! What the dialog says, and the question after an import.

    use serde_json::json;

    use super::*;
    use crate::words::Speech;
    use crate::words::issues::{issue_place, issue_said, technical_details};

    /// A file the service's check refuses: what is wrong in German, and
    /// where in words; the English under the details.
    #[test]
    fn a_refused_file_is_said_in_german_first_and_where_in_words() {
        let speech = Speech::default();
        let failure = Failure {
            code: FailureCode::ValidationFailed,
            data: Some(json!({ "issues": [{
                "path": "curves[2].points[3][1]",
                "message": "must be between 0 and 100, found 120",
                "code": "out_of_range",
                "params": { "min": 0, "max": 100, "found": 120, "unit": "percent" },
            }] })),
        };
        let issues = said::issues_of(&failure);
        assert_eq!(issues.len(), 1);
        let locale = speech.locale();
        assert_eq!(
            issue_place(&issues[0].path, None, locale).as_deref(),
            Some("Kurve 3, Punkt 4, Leistung")
        );
        let said = issue_said(&issues[0], locale);
        assert_eq!(said, "Erlaubt sind 0 % bis 100 %; eingetragen ist 120 %.");
        assert!(!said.contains("must be between"));
        assert_eq!(technical_details(locale), "Technische Details");
        // A code this build has no German for is said in the service's
        // English.
        let newer = Failure {
            code: FailureCode::ValidationFailed,
            data: Some(json!({ "issues": [{
                "path": "", "message": "something only a newer service says", "code": "brand_new",
            }] })),
        };
        let issues = said::issues_of(&newer);
        assert_eq!(
            issue_said(&issues[0], locale),
            "something only a newer service says"
        );
        assert_eq!(issue_place(&issues[0].path, None, locale), None);
    }

    /// "keeps the English and the path under the details, folded": the
    /// details stand folded under "Technische Details" and hold the path and
    /// the service's English.
    #[test]
    fn the_english_and_the_path_stand_under_the_details_folded() {
        let failure = Failure {
            code: FailureCode::ValidationFailed,
            data: Some(json!({ "issues": [{
                "path": "curves[2].points[3][1]",
                "message": "must be between 0 and 100, found 120",
                "code": "out_of_range",
                "params": { "min": 0, "max": 100, "found": 120, "unit": "percent" },
            }] })),
        };
        let state = State::from_preferences(&crate::preferences::Preferences::default());
        let ctx = egui::Context::default();
        crate::look::apply(&ctx, true);
        let mut read = None;
        for _ in 0..2 {
            let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
                let parts = why(
                    ui,
                    Id::NULL.with("import"),
                    &failure,
                    "Die Datei wurde nicht übernommen.",
                    None,
                    400.0,
                    &crate::look::DARK,
                    &state,
                );
                read = parts.iter().find_map(|part| match part {
                    Part::Details(details) => {
                        let (open, summary, said) = details.read();
                        Some((open, summary.to_owned(), said))
                    }
                    _ => None,
                });
            });
            output.textures_delta.clear();
        }
        let (open, summary, said) = read.expect("the details");
        assert!(!open);
        assert_eq!(summary, "Technische Details");
        assert!(said.contains("curves[2].points[3][1]"), "{said}");
        assert!(
            said.contains("must be between 0 and 100, found 120"),
            "{said}"
        );
    }

    #[test]
    fn a_file_that_is_not_json_says_where_the_reader_stopped() {
        let speech = Speech::default();
        let failure = Failure {
            code: FailureCode::NotJson,
            data: Some(json!({
                "message": "EOF while parsing an object at line 3 column 7",
                "line": 3, "column": 7,
            })),
        };
        assert_eq!(
            speech.unreadable_why("not_json", failure.data.as_ref()),
            "Die Datei ist kein gültiges JSON (Zeile 3, Spalte 7)."
        );
        assert_eq!(
            said::parser_said(&failure).as_deref(),
            Some("EOF while parsing an object at line 3 column 7")
        );
    }

    /// Trying again cannot help where the service said no to the file or to
    /// the session.
    #[test]
    fn the_import_is_held_where_trying_again_cannot_help() {
        assert!(is_final(Some(&Failure::of(FailureCode::ValidationFailed))));
        assert!(is_final(Some(&Failure::of(FailureCode::Unauthorized))));
        assert!(!is_final(Some(&Failure::of(FailureCode::Conflict))));
        assert!(!is_final(Some(&Failure::of(FailureCode::Unreachable))));
        assert!(!is_final(None));
    }

    /// The question counts what came in, not "a change".
    #[test]
    fn the_question_after_an_import_counts_what_came_in() {
        let speech = Speech::default();
        let body = speech.import_kept_body(2, 0, 0, Some("Leistung"));
        assert!(
            body.contains("2 Profile, 0 Kurven, 0 eigene Sensoren"),
            "{body}"
        );
        assert!(body.contains("„Leistung“"), "{body}");
        assert_eq!(speech.import_kept(), "Import ist aktiv – behalten?");
    }
}
