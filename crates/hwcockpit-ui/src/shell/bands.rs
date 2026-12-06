// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The warnings over every page beside the sealed file (`sealed.rs`): three
//! warnings' banners.
//!
//! - **The emergency rule without a reading** (`EMERGENCY_SOURCE_LOST`,
//!   ADR-0059), while the service says `emergency_state: "source_lost"`: the
//!   safeguard behind the curves has gone quiet. The curves go on regulating
//!   for thirty seconds, and then every output goes back to its board until the
//!   source is back for as long (ADR-0223), which the sentence says; what is
//!   gone goes without a sound, which is the whole reason for saying it. It
//!   never stands beside the emergency: a rule that has taken hold reads its
//!   sources.
//! - **A bus another program holds** (`BUS_BUSY`, ADR-0083), while the status
//!   names one in `busy`: HardwareCockpit never goes round the lock, so the values
//!   behind it are missing and its fans are not driven until it lets go. Where the
//!   service raises `bus_held` for one of them (ADR-0220), the sentence says what
//!   that alarm means instead: the fans taken over there stay at their last duty,
//!   and neither full speed nor the handback reaches them (`bus_held_why`).
//! - **Readings overdue**, while frames have stayed away for three cycles
//!   although the connection stands (`Model::overdue_since`): the service
//!   answers and does not send. The page under it is drawn stale - its ink the
//!   second one - by the frame (`State::stale`).
//!
//! The first two are stacked: the name in bold with its glyph, 2 px under
//! it the sentence in `ink_dim`. The third is one paragraph, the glyph and
//! the sentence in the ink. Each is a warning's banner: an edge of `line`
//! with the left one 3 px of `warn`, on `bg_panel`, padded 8 px by 12 px, at
//! `size::BODY`, the glyph in `warn`; `look::GAP` under each, as the
//! column sets its parts apart.
//!
//! What they say is said once in the window's status region: [`notices`],
//! handed to `access::announce`.

use egui::{Rect, Ui, pos2, vec2};

use super::icons::{self, Icon};
use super::text::{Face, Text, line_height, wrapped};
use crate::look::{self, Palette, SPACE, size};
use crate::model::Model;
use crate::words::Words;

/// The band's edges and padding.
const EDGE_LEFT: f32 = 3.0;
const EDGE: f32 = 1.0;
const PAD_Y: f32 = SPACE[3];
const PAD_X: f32 = SPACE[5];

/// Between the name and the sentence (2 px).
const STACK_GAP: f32 = SPACE[0];

/// Where an inline glyph stands under its line's baseline, in em; the
/// glyph is an em of the type wide.
const GLYPH_DROP: f32 = 0.14;

/// What each band says, in the order they are drawn: a stacked
/// band's name and sentence, or a paragraph alone.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Band {
    Stacked { name: String, also: String },
    Said(String),
}

/// The bands that stand, in their order: the rule's lost source, the bus,
/// and - after the sealed file, which `sealed.rs` draws between them -
/// the readings overdue. The first two, then the last.
pub(crate) fn standing(model: &Model, words: &dyn Words) -> (Vec<Band>, Option<Band>) {
    let mut before = Vec::new();
    if let Some(status) = &model.status {
        if status.emergency_state == "source_lost" {
            before.push(Band::Stacked {
                name: words.emergency_source_lost().to_owned(),
                also: words.emergency_source_lost_why().to_owned(),
            });
        }
        if !status.busy.is_empty() {
            before.push(Band::Stacked {
                name: words.bus_busy().to_owned(),
                also: bus_why(status, words),
            });
        }
    }
    let overdue = model
        .overdue_since()
        .map(|since| Band::Said(words.readings_overdue(&words.moment(since))));
    (before, overdue)
}

/// What the band of a busy bus says: the busy sources, and - where the service
/// holds `bus_held` active for some of them (ADR-0220) - that the fans taken
/// over there stay at their last duty. Only of a source the same status says is
/// busy, so that the two halves of the sentence never disagree.
fn bus_why(status: &hwcockpit_ipc::SystemStatus, words: &dyn Words) -> String {
    let mut held: Vec<String> = Vec::new();
    for alarm in &status.alarms {
        if alarm.code == "bus_held"
            && crate::alarms::active(alarm)
            && let Some(source) = alarm.source.as_ref()
            && status.busy.contains(source)
            && !held.contains(source)
        {
            held.push(source.clone());
        }
    }
    if held.is_empty() {
        words.bus_busy_why(&status.busy)
    } else {
        words.bus_held_why(&status.busy, &held)
    }
}

/// The sentences of the bands over the page for the window's status region: the
/// bands that are not alarms - the rule's lost source, the bus another program
/// holds, the sealed file and the readings overdue -, each as its band says it
/// and each at most once. Equal from one status to the next while nothing
/// changes, which keeps the region quiet (`access::announce`).
pub(crate) fn notices(model: &Model, words: &dyn Words) -> Vec<String> {
    let status = model.status.as_ref();
    let said = [
        status
            .filter(|status| status.emergency_state == "source_lost")
            .map(|_| {
                format!(
                    "{}. {}",
                    words.emergency_source_lost(),
                    words.emergency_source_lost_why()
                )
            }),
        status
            .filter(|status| !status.busy.is_empty())
            .map(|status| format!("{}. {}", words.bus_busy(), bus_why(status, words))),
        status
            .filter(|status| status.config_sealed.is_some())
            .map(|_| {
                let (name, why) = super::sealed::said(model, words);
                format!("{name}. {why}")
            }),
        // The saved hardware state the service could not read (ADR-0223;
        // `unreadable.rs`).
        status
            .filter(|status| status.holding.as_deref() == Some("state_unreadable"))
            .map(|_| {
                format!(
                    "{}. {}",
                    words.state_unreadable(),
                    words.state_unreadable_why()
                )
            }),
        model
            .overdue_since()
            .map(|since| words.readings_overdue(&words.moment(since))),
    ];
    let mut notices: Vec<String> = Vec::new();
    for sentence in said.into_iter().flatten() {
        if !notices.contains(&sentence) {
            notices.push(sentence);
        }
    }
    notices
}

/// Draws the bands from the top of `column`; says where what follows
/// begins.
pub(crate) fn show(ui: &Ui, column: Rect, bands: &[Band], palette: &Palette) -> f32 {
    let mut top = column.min.y;
    for band in bands {
        top = one(
            ui,
            Rect::from_min_max(pos2(column.min.x, top), column.max),
            band,
            palette,
        );
    }
    top
}

/// One band from the top of `column`; says where what follows begins.
fn one(ui: &Ui, column: Rect, band: &Band, palette: &Palette) -> f32 {
    let painter = ui.painter();
    let inner = column.width() - EDGE_LEFT - EDGE - 2.0 * PAD_X;
    let glyph = size::BODY;
    let line = line_height(size::BODY);
    // The first line carries the glyph and the space after it.
    let (named, sentence): (Vec<Text>, Vec<Text>) = match band {
        Band::Stacked { name, also } => (
            wrapped(
                painter,
                &format!(" {name}"),
                Face::Bold,
                size::BODY,
                palette.ink,
                inner,
                glyph,
            ),
            wrapped(
                painter,
                also,
                Face::Body,
                size::BODY,
                palette.ink_dim,
                inner,
                0.0,
            ),
        ),
        Band::Said(said) => (
            wrapped(
                painter,
                &format!(" {said}"),
                Face::Body,
                size::BODY,
                palette.ink,
                inner,
                glyph,
            ),
            Vec::new(),
        ),
    };
    #[expect(clippy::cast_precision_loss, reason = "a few lines")]
    let lines = (named.len() + sentence.len()) as f32;
    let gap = if sentence.is_empty() { 0.0 } else { STACK_GAP };
    let height = 2.0 * (EDGE + PAD_Y) + line * lines + gap;
    let rect = Rect::from_min_size(column.min, vec2(column.width(), height));
    crate::pages::curve_editor::curve_findings::frame(ui, rect, palette.warn, palette);
    let left = rect.min.x + EDGE_LEFT + PAD_X;
    let mut y = rect.min.y + EDGE + PAD_Y;
    for (index, text) in named.iter().enumerate() {
        let mut x = left;
        if index == 0 {
            let baseline = y + text.baseline_in(line);
            icons::paint(
                ui,
                Icon::Warning,
                Rect::from_min_size(
                    pos2(x, baseline + GLYPH_DROP * size::BODY - size::BODY),
                    vec2(size::BODY, size::BODY),
                ),
                palette.warn,
            );
            x += glyph;
        }
        text.paint_in_line(painter, pos2(x, y), line);
        y += line;
    }
    y += gap;
    for text in &sentence {
        text.paint_in_line(painter, pos2(left, y), line);
        y += line;
    }
    rect.max.y + look::GAP
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bridge::Connection;
    use crate::words::Speech;
    use hwcockpit_ipc::SystemStatus;

    fn status(state: &str, busy: &[&str]) -> SystemStatus {
        let mut status: SystemStatus = serde_json::from_value(serde_json::json!({
            "regulating": true, "emergency": false, "emergency_state": state,
            "uptime_s": 1, "cycles": 1,
        }))
        .expect("a status");
        status.busy = busy.iter().map(|prefix| (*prefix).to_owned()).collect();
        status
    }

    /// The lost source and the held bus stand while the
    /// status says them, in that order, each with its name and sentence;
    /// readings that stopped while the connection stands come after the
    /// sealed file, and none of it while the frames come.
    #[test]
    fn each_band_stands_while_the_service_says_it() {
        let speech = Speech::default();
        let mut model = Model {
            connected: true,
            status: Some(status("armed", &[])),
            ..Model::default()
        };
        assert_eq!(standing(&model, &*speech), (Vec::new(), None));
        model.status = Some(status("source_lost", &["lpc/nct6798d"]));
        let (before, overdue) = standing(&model, &*speech);
        assert_eq!(
            before,
            [
                Band::Stacked {
                    name: "Notfallregel ohne Messwert".to_owned(),
                    also: speech.emergency_source_lost_why().to_owned(),
                },
                Band::Stacked {
                    name: "Hardwarezugang belegt".to_owned(),
                    also: "Ein anderes Programm hält den Zugang zu lpc/nct6798d fest. HardwareCockpit wartet, statt dazwischenzugreifen: Die Messwerte dort fehlen, und die Lüfter daran steuert HardwareCockpit erst wieder an, wenn der Zugang frei wird. Beende das Programm, das ihn gerade belegt.".to_owned(),
                },
            ]
        );
        assert_eq!(overdue, None);
        // Frames stayed away for three cycles, the connection standing.
        model.connection = Some(Connection {
            connected: true,
            ..Connection::default()
        });
        model.heard_at = Some(1_791_788_764_000);
        model.clock = crate::model::Clock::of(|| 1_791_788_767_000);
        let (_, overdue) = standing(&model, &*speech);
        let Some(Band::Said(said)) = overdue else {
            panic!("no band for readings that stopped");
        };
        assert!(said.starts_with("Seit "), "{said}");
        assert!(said.ends_with(" kommen keine Messwerte an, obwohl die Verbindung steht."));
    }

    /// ADR-0220: while the service holds `bus_held` for a busy source, the band
    /// of the busy bus says that the fans taken over there stay at their last
    /// duty - in the band and in the status region alike. An alarm that is over
    /// leaves the band as it was.
    #[test]
    fn a_held_bus_says_its_fans_stay_where_they_were() {
        let speech = Speech::default();
        let busy = ["lpc/nct6798d".to_owned(), "smbus/0".to_owned()];
        let mut status = status("armed", &["lpc/nct6798d", "smbus/0"]);
        let held = |state: &str| {
            serde_json::from_value::<hwcockpit_ipc::Alarm>(serde_json::json!({
                "id": 1, "code": "bus_held", "priority": "high", "state": state,
                "since": 0, "source": "lpc/nct6798d",
            }))
            .expect("an alarm")
        };
        status.alarms = vec![held("active_unacknowledged")];
        let model = Model {
            connected: true,
            status: Some(status.clone()),
            ..Model::default()
        };
        let said = speech.bus_held_why(&busy, &["lpc/nct6798d".to_owned()]);
        let (before, _) = standing(&model, &*speech);
        assert_eq!(
            before,
            [Band::Stacked {
                name: speech.bus_busy().to_owned(),
                also: said.clone(),
            }]
        );
        assert_eq!(
            notices(&model, &*speech),
            [format!("{}. {said}", speech.bus_busy())]
        );

        status.alarms = vec![held("cleared_unacknowledged")];
        let model = Model {
            connected: true,
            status: Some(status),
            ..Model::default()
        };
        let (before, _) = standing(&model, &*speech);
        assert_eq!(
            before,
            [Band::Stacked {
                name: speech.bus_busy().to_owned(),
                also: speech.bus_busy_why(&busy),
            }]
        );
    }
}
