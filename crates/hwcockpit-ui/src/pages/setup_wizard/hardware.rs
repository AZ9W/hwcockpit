// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Step 1 of the setup, what the machine has and what it does not.
//!
//! Two lists of equal weight. What was found says what it offers, the
//! devices named as `devices.rs` names them, each with how far its
//! readings are trusted, whether it may be written, what writing rests on
//! and whether its first takeover waits for an answer; the ports this build
//! only reads stand in a group of their own under it. What was not
//! found says why: the service's warnings, the driver's problem with its
//! warning. Where the service takes no fan over, this is as far as the setup
//! goes, said first with the whole of why (`setup.unarmed`, decided on
//! 2026-10-09).
//!
//! Under both, as wide as they are: what the emergency rules watch on this
//! machine and what they do not (NF-014, ADR-0253; `watched.rs`) - the
//! processor, the graphics, the drives, each with the temperature its rule
//! takes hold at or why none watches it, and in one sentence what no rule
//! watches.
//!
//! The drives' models and the interfaces' adapters come from the window's
//! inventory (`inventory.rs`), as the sensors page has them; until they
//! answer, the word for the class stands with the identifier under it.
//!
//! A line about the kernel driver carries the button that installs or renews
//! it (`components/driver_install.rs`), at the end of the line or under it at
//! the end: what is said keeps 16 em beside it, the button is as wide as its
//! column, and the two are set to the line's top. Measured under
//! `--mock-driver=outdated` at 1240 by 1000 on 2026-11-02: the line 582 wide, what
//! is said 290.09 beside the column's 233.91, 10 apart.

#![expect(
    clippy::indexing_slicing,
    reason = "indexes from before the lint; replaced by `get` and iterators when this file is next worked on"
)]
use egui::{Pos2, Rect, Ui, pos2, vec2};

use super::{
    Did, Edge, ITEM_GAP, ITEM_X, ITEM_Y, Item, ItemLine, Look, Part, STAGE_GAP, bar, item,
    item_height, item_room, item_type, line, paint, panel_head, paragraph, say, sentences,
    stage_head, two_columns,
};
use crate::components::driver_install::{self, DriverInstall};
use crate::components::panel;
use crate::components::tag::Tag;
use crate::components::trust_tag::TrustTag;
use crate::devices::{Naming, known_names};
use crate::installing::Place;
use crate::look::{self, Palette, SPACE, mix_oklab, size};
use crate::model::Model;
use crate::pages::overview::figures::short;
use crate::polled::Turn;
use crate::setup::{Machine, Setup};
use crate::shell::State;
use crate::shell::icons::Icon;
use crate::shell::snapped;
use crate::shell::text::Face;
use crate::words::Words;

/// One device, as the identifiers of its sensors and outputs name it
/// (`Device`).
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Device {
    pub(super) prefix: String,
    pub(super) title: String,
    pub(super) detail: Option<String>,
    pub(super) sensors: usize,
    pub(super) controls: usize,
    pub(super) writable: bool,
    pub(super) simulator: bool,
    pub(super) trust: Option<String>,
    pub(super) writing: Option<String>,
    pub(super) consent: Option<String>,
}

/// One line of what is missing, and why (`Missing`).
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Missing {
    pub(super) title: String,
    pub(super) why: Option<String>,
    pub(super) detail: Option<String>,
    pub(super) versions: Option<String>,
    /// The warning whose button installs the kernel driver, where the line
    /// is about it (`install`).
    pub(super) install: Option<String>,
}

/// What step 1 says: the devices, the ports only read, what is missing, and
/// why it goes no further.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Said {
    pub(super) driver: Option<String>,
    pub(super) devices: Vec<Device>,
    pub(super) read_only: Vec<Missing>,
    pub(super) missing: Vec<Missing>,
    pub(super) blocked: Vec<String>,
    pub(super) sensors: usize,
    pub(super) controls: usize,
}

/// Whether the line of a driver's warning carries the driver's problem
/// beneath it: missing, its library refused for its signature, its signer
/// or its version - whichever kind (ADR-0269), the problem names each part
/// that did not match -, or too new for this build - whose version the
/// problem names. Not an older package, whose line carries the two
/// versions instead. Whether the button stands beside the line is
/// `driver_install::offered_for`'s.
fn shows_the_problem(code: &str) -> bool {
    matches!(
        code,
        "driver_unavailable"
            | "driver_untrusted"
            | "driver_certificate_new"
            | "driver_library_outdated"
            | "driver_too_new"
    )
}

/// What step 1 says of this machine.
pub(super) fn said(
    model: &Model,
    machine: &Machine<'_>,
    naming: &Naming<'_>,
    words: &dyn Words,
) -> Said {
    let info = model.info.as_ref();
    let chips = info.map_or(&[][..], |info| &info.chips);
    let mut devices: Vec<Device> = Vec::new();
    let entry = |devices: &mut Vec<Device>, id: &str| -> usize {
        let named = naming.of(id);
        if let Some(at) = devices
            .iter()
            .position(|device| device.prefix == named.prefix)
        {
            return at;
        }
        devices.push(Device {
            writable: named.chip.as_ref().is_some_and(|chip| chip.writable),
            trust: named.chip.as_ref().map(|chip| chip.trust.clone()),
            writing: named.chip.as_ref().and_then(|chip| chip.writing.clone()),
            consent: named.chip.as_ref().and_then(|chip| chip.consent.clone()),
            prefix: named.prefix,
            title: named.title,
            detail: named.detail,
            sensors: 0,
            controls: 0,
            simulator: named.simulator,
        });
        devices.len() - 1
    };
    for sensor in machine.sensors {
        let at = entry(&mut devices, &sensor.id);
        devices[at].sensors += 1;
    }
    for control in machine.controls {
        let at = entry(&mut devices, &control.id);
        devices[at].controls += 1;
        if !chips.iter().any(|chip| chip.prefix == devices[at].prefix) && control.writable {
            devices[at].writable = true;
        }
    }

    let blocked = Setup::unarmed(machine);
    let codes = info.map_or(&[][..], |info| &info.warnings);
    let problem = info
        .filter(|info| !info.driver.usable)
        .and_then(|info| info.driver.problem.clone());
    let versions = info.and_then(|info| {
        Some(words.driver_versions(
            info.driver.installed.as_deref()?,
            info.driver.minimum.as_deref()?,
        ))
    });
    let mut missing: Vec<Missing> = codes
        .iter()
        .filter(|code| !blocked.contains(code))
        .map(|code| Missing {
            title: words.warning(code),
            why: words.warning_why(code).map(str::to_owned),
            detail: shows_the_problem(code).then(|| problem.clone()).flatten(),
            versions: (code == "driver_outdated")
                .then(|| versions.clone())
                .flatten(),
            install: driver_install::offered_for(code).then(|| code.clone()),
        })
        .collect();
    // Not beside a warning that names the driver already - one too new for
    // this build included, where installing would not help.
    if problem.is_some() && !codes.iter().any(|code| code.starts_with("driver_")) {
        missing.push(Missing {
            title: words.warning("driver_unavailable"),
            why: words.warning_why("driver_unavailable").map(str::to_owned),
            detail: problem,
            versions: None,
            install: Some("driver_unavailable".to_owned()),
        });
    }
    let read_only = machine
        .controls
        .iter()
        .filter(|control| !control.writable)
        .map(|control| Missing {
            title: machine.display_name(control),
            why: Some(words.read_only_port_why().to_owned()),
            detail: Some(short(&control.id)),
            versions: None,
            install: None,
        })
        .collect();
    let driver = info.filter(|info| info.driver.usable).map(|info| {
        format!(
            "PawnIO {}",
            info.driver.version.as_deref().unwrap_or_default()
        )
    });
    Said {
        driver,
        devices,
        read_only,
        missing,
        blocked,
        sensors: machine.sensors.len(),
        controls: machine.controls.len(),
    }
}

/// The good news's tag: the colour of good news, its edge
/// at 45 % - a border, `CanvasText` in a contrast theme.
fn writable_tag(painter: &egui::Painter, word: &str, palette: &Palette) -> Tag {
    Tag::new(
        painter,
        word,
        palette.good,
        if palette.forced.is_some() {
            palette.line
        } else {
            mix_oklab(palette.good, 0.45, palette.bg_panel)
        },
    )
}

/// A device's line of what was found: the strong name and its tags on one
/// row, what it offers, and the identifier under a class word.
/// Says how tall it stood; draws where `at` is given.
#[expect(
    clippy::too_many_arguments,
    reason = "the line, where it goes and the frame's state"
)]
#[expect(
    clippy::too_many_lines,
    reason = "the name with its tags, then its lines, measured and drawn"
)]
fn device_item(
    ui: &Ui,
    left: f32,
    top: f32,
    width: f32,
    device: &Device,
    first: bool,
    draw: bool,
    palette: &Palette,
    words: &dyn Words,
    state: &mut State,
) -> f32 {
    let painter = ui.painter().clone();
    let border = if first { 0.0 } else { 1.0 };
    let x = left + 1.0 + ITEM_X;
    let y = top + border + ITEM_Y;
    let room = item_room(width);
    let words_x = x + size::BODY + ITEM_GAP;
    // The name and its tags, wrapping as a row of parts, 2 px between lines
    // and 8 px between parts, on the name's baseline.
    let name = crate::shell::text::Text::new(
        &painter,
        &device.title,
        Face::Bold,
        size::BODY,
        0.0,
        palette.ink,
    );
    let name_line = line(size::BODY);
    let baseline = name.baseline_in(name_line);
    let mut tags: Vec<(Tag, Option<String>)> = Vec::new();
    let trust = TrustTag::new(
        &painter,
        device.trust.as_deref(),
        true,
        None,
        palette,
        words,
    );
    let rw = if device.writable {
        writable_tag(&painter, words.chip_read_write(), palette)
    } else {
        Tag::plain(&painter, words.chip_read_only(), palette)
    };
    let writing = words.writing_mark(device.writing.as_deref(), Some(&device.prefix));
    let mut rows: Vec<Vec<(f32, Option<usize>)>> = vec![vec![(name.width(), None)]];
    let mut used = name.width();
    let mut place = |wide: f32, index: usize, rows: &mut Vec<Vec<(f32, Option<usize>)>>| {
        if used + SPACE[3] + wide > room + 0.01 {
            rows.push(vec![(wide, Some(index))]);
            used = wide;
        } else {
            if let Some(row) = rows.last_mut() {
                row.push((wide, Some(index)));
            }
            used += SPACE[3] + wide;
        }
    };
    if let Some(trust) = &trust {
        place(trust.width(), usize::MAX, &mut rows);
    }
    place(rw.width(), tags.len(), &mut rows);
    tags.push((rw, None));
    if !writing.is_empty() {
        let tag = Tag::plain(&painter, writing, palette);
        place(tag.width(), tags.len(), &mut rows);
        tags.push((
            tag,
            Some(
                words
                    .writing_why(device.writing.as_deref(), Some(&device.prefix))
                    .to_owned(),
            ),
        ));
    }
    if device.consent.as_deref() == Some("awaiting") {
        let tag = Tag::plain(&painter, words.consent_waiting(), palette);
        place(tag.width(), tags.len(), &mut rows);
        tags.push((tag, Some(words.consent_waiting_why().to_owned())));
    }
    #[expect(clippy::cast_precision_loss, reason = "a row or two")]
    let head = name_line * rows.len() as f32 + SPACE[0] * (rows.len() - 1) as f32;
    let offers = words.device_offers(device.sensors, device.controls);
    let mut more: Vec<ItemLine<'_>> = vec![ItemLine::plain(&offers)];
    if device.simulator {
        more.push(ItemLine::plain(words.simulator_why()));
    }
    if let Some(detail) = &device.detail {
        more.push(ItemLine::detail(detail));
    }
    let rest: f32 = more
        .iter()
        .map(|item_line| {
            let (face, at) = if item_line.detail {
                (Face::Mono, size::TEXT)
            } else {
                (Face::Body, size::TEXT)
            };
            SPACE[0] + paragraph(&painter, item_line.text, face, at, palette.ink_dim, room).1
        })
        .sum();
    let height = border + 2.0 * ITEM_Y + head + rest;
    if !draw {
        return height;
    }
    if !first {
        painter.rect_filled(
            snapped(
                ui,
                Rect::from_min_size(pos2(left + 1.0, top), vec2(width - 2.0, 1.0)),
            ),
            0.0,
            palette.line_soft,
        );
    }
    crate::shell::icons::paint(
        ui,
        Icon::Done,
        Rect::from_min_size(pos2(x, y + 0.2 * size::BODY), vec2(size::BODY, size::BODY)),
        palette.good,
    );
    let mut row_top = y;
    for (index, row) in rows.iter().enumerate() {
        let mut at = words_x;
        for (wide, which) in row {
            let base = row_top + baseline;
            match which {
                None => name.paint_on_baseline(&painter, at, base),
                Some(usize::MAX) => {
                    if let Some(trust) = &trust {
                        trust.show(
                            ui,
                            egui::Id::NULL.with(("setup trust", &device.prefix)),
                            pos2(at, base - trust.baseline()),
                            palette,
                            state,
                        );
                    }
                }
                Some(tag_at) => {
                    let (tag, why) = &tags[*tag_at];
                    tag.show(
                        ui,
                        egui::Id::NULL.with(("setup tag", &device.prefix, *tag_at)),
                        pos2(at, base - tag.baseline()),
                        why.as_deref(),
                        palette,
                        state,
                    );
                }
            }
            at += wide + SPACE[3];
        }
        row_top += name_line
            + if index + 1 < rows.len() {
                SPACE[0]
            } else {
                0.0
            };
    }
    let mut at = y + head;
    for item_line in &more {
        at += SPACE[0];
        let (face, size_of) = if item_line.detail {
            (Face::Mono, size::TEXT)
        } else {
            (Face::Body, size::TEXT)
        };
        at += say(
            &painter,
            item_line.text,
            face,
            size_of,
            palette.ink_dim,
            words_x,
            at,
            room,
        );
    }
    height
}

/// A panel of findings with a heading: drawn where `draw`; says how tall it
/// stood. `devices` go first, then the plain findings, then the foot.
#[expect(
    clippy::too_many_arguments,
    reason = "the panel's parts and the frame's state"
)]
fn findings(
    ui: &Ui,
    at: Pos2,
    width: f32,
    head: (Icon, egui::Color32, &str),
    devices: &[Device],
    items: &[Item<'_>],
    installs: &[Option<&str>],
    foot: Option<&str>,
    draw: bool,
    palette: &Palette,
    words: &dyn Words,
    state: &mut State,
) -> f32 {
    let painter = ui.painter().clone();
    let ground = draw.then(|| panel::ground(ui));
    let head_height = 2.0 + 2.0 * SPACE[3] + line(size::TEXT);
    if draw {
        panel_head(
            ui,
            at.x,
            at.y,
            width,
            Some((head.0, head.1)),
            head.2,
            palette,
        );
    }
    let mut y = at.y + head_height;
    let mut first = true;
    for device in devices {
        y += device_item(
            ui, at.x, y, width, device, first, draw, palette, words, state,
        );
        first = false;
    }
    for (index, found) in items.iter().enumerate() {
        y += if let Some(Some(code)) = installs.get(index) {
            driving_item(
                ui, at.x, y, width, found, code, first, draw, palette, words, state,
            )
        } else if draw {
            item(ui, at.x, y, width, found, first, palette)
        } else {
            item_height(&painter, found, width, palette) + if first { 0.0 } else { 1.0 }
        };
        first = false;
    }
    if let Some(foot) = foot {
        let room = width - 2.0 - 2.0 * SPACE[5];
        let (lines, high) = paragraph(
            &painter,
            foot,
            Face::Body,
            size::NOTE,
            palette.ink_faint,
            room,
        );
        if draw {
            painter.rect_filled(
                snapped(
                    ui,
                    Rect::from_min_size(pos2(at.x + 1.0, y), vec2(width - 2.0, 1.0)),
                ),
                0.0,
                palette.line_soft,
            );
            paint(
                &painter,
                &lines,
                pos2(at.x + 1.0 + SPACE[5], y + 1.0 + SPACE[4]),
                size::NOTE,
            );
        }
        y += 1.0 + 2.0 * SPACE[4] + high;
    }
    let height = y + 1.0 - at.y;
    if let Some(ground) = ground {
        panel::frame(
            ui,
            ground,
            Rect::from_min_size(at, vec2(width, height)),
            palette,
        );
        super::panel_region(ui, head.2, Rect::from_min_size(at, vec2(width, height)));
    }
    height
}

/// Draws step 1 from `top`; says how tall it stood with its bar, and what
/// was pressed.
#[expect(
    clippy::too_many_arguments,
    reason = "the step's place, what it reads and the frame's state"
)]
#[expect(clippy::too_many_lines, reason = "the step's parts in their order")]
pub(super) fn show(
    ui: &Ui,
    left: f32,
    top: f32,
    width: f32,
    model: &Model,
    machine: &Machine<'_>,
    palette: &Palette,
    words: &dyn Words,
    state: &mut State,
) -> (f32, Vec<Did>) {
    let painter = ui.painter().clone();
    let turn = Turn {
        now: state.now,
        connected: model.connected,
        renewed: model.layout.as_ref().map(|layout| layout.layout),
        hidden: state.hidden,
    };
    let drives = state.inventory.drives(turn, &mut state.requests).to_vec();
    let interfaces = state
        .inventory
        .interfaces(turn, &mut state.requests)
        .to_vec();
    let naming = Naming::new(
        model.info.as_ref(),
        known_names(&drives, &interfaces, words),
        words,
    );
    let said = said(model, machine, &naming, words);

    let mut y = top;
    y += stage_head(
        ui,
        left,
        y,
        width,
        words.hardware_title(),
        &[words.hardware_lede()],
        palette,
    );
    if !said.blocked.is_empty() {
        y += STAGE_GAP;
        let mut lines: Vec<(String, bool)> = vec![(words.setup_blocked().to_owned(), true)];
        for code in &said.blocked {
            lines.push((words.warning(code), true));
            if let Some(why) = words.warning_why(code) {
                lines.push((why.to_owned(), false));
            }
        }
        let borrowed: Vec<(&str, bool)> = lines
            .iter()
            .map(|(text, strong)| (text.as_str(), *strong))
            .collect();
        y += sentences(ui, left, y, width, &borrowed, Edge::Warn, true, palette);
    }
    y += STAGE_GAP;

    let two = two_columns(ui);
    let column = if two {
        (width - look::GAP) / 2.0
    } else {
        width
    };
    let driver_item = said.driver.as_ref().map(|driver| Item {
        glyph: Icon::Done,
        colour: palette.good,
        lines: vec![
            ItemLine::strong(driver),
            ItemLine::plain(words.driver_why()),
        ],
    });
    let found_items: Vec<Item<'_>> = driver_item.into_iter().collect();
    let read_only: Vec<Item<'_>> = said
        .read_only
        .iter()
        .map(|missing| Item {
            glyph: Icon::Done,
            colour: palette.ink_faint,
            lines: lines_of(missing),
        })
        .collect();
    let missing: Vec<Item<'_>> = if said.missing.is_empty() {
        vec![Item {
            glyph: Icon::Done,
            colour: palette.good,
            lines: vec![ItemLine::plain(words.nothing_missing())],
        }]
    } else {
        said.missing
            .iter()
            .map(|missing| Item {
                glyph: Icon::Absent,
                colour: palette.ink_faint,
                lines: lines_of(missing),
            })
            .collect()
    };

    // What was found: the driver first, then the devices, drawn in that
    // order.
    let found_head = (Icon::Done, palette.good, words.found());
    let found_height = found_panel(
        ui,
        pos2(left, y),
        column,
        found_head,
        &found_items,
        &said.devices,
        palette,
        words,
        state,
    );
    let mut first_column = found_height;
    if !read_only.is_empty() {
        first_column += look::GAP;
        first_column += findings(
            ui,
            pos2(left, y + found_height + look::GAP),
            column,
            (Icon::Done, palette.ink_faint, words.found_read_only()),
            &[],
            &read_only,
            &[],
            None,
            true,
            palette,
            words,
            state,
        );
    }
    let (missing_at, below) = if two {
        (pos2(left + column + look::GAP, y), 0.0)
    } else {
        (
            pos2(left, y + first_column + look::GAP),
            first_column + look::GAP,
        )
    };
    let installs: Vec<Option<&str>> = said
        .missing
        .iter()
        .map(|missing| missing.install.as_deref())
        .collect();
    let missing_height = findings(
        ui,
        missing_at,
        column,
        (Icon::Absent, palette.ink_faint, words.not_found()),
        &[],
        &missing,
        &installs,
        Some(words.hardware_foot()),
        true,
        palette,
        words,
        state,
    );
    y += if two {
        first_column.max(missing_height)
    } else {
        below + missing_height
    };

    // What the emergency rules watch on this machine and what they do not,
    // as wide as both (NF-014, ADR-0253): before a curve is made, so that
    // nobody takes one for protection it does not give.
    let guarded = crate::watched::parts(
        model.info.as_ref(),
        machine.sensors,
        words.watched_processor(),
    );
    if !guarded.is_empty() {
        let values: Vec<String> = guarded
            .iter()
            .map(|part| crate::watched::said(part.guard, words))
            .collect();
        let items: Vec<Item<'_>> = guarded
            .iter()
            .zip(&values)
            .map(|(part, value)| {
                let (glyph, colour) = if part.guard.watched() {
                    (Icon::Done, palette.good)
                } else {
                    (Icon::Absent, palette.ink_faint)
                };
                Item {
                    glyph,
                    colour,
                    lines: vec![ItemLine::strong(&part.name), ItemLine::plain(value)],
                }
            })
            .collect();
        let foot = format!("{} {}", words.watched_lede(), words.watched_foot());
        y += look::GAP;
        y += findings(
            ui,
            pos2(left, y),
            width,
            (Icon::Shield, palette.ink_dim, words.watched_title()),
            &[],
            &items,
            &[],
            Some(&foot),
            true,
            palette,
            words,
            state,
        );
    }

    let natural = y + look::GAP;
    let parts = [
        Part::Button {
            id: "later",
            word: words.setup_later(),
            look: Look::Ghost,
            enabled: true,
            did: Did::Later,
        },
        Part::Hint(words.found_totals(said.sensors, said.controls)),
        Part::Button {
            id: "back",
            word: words.back(),
            look: Look::Plain,
            enabled: false,
            did: Did::Back,
        },
        Part::Button {
            id: "next",
            word: words.next(),
            look: Look::Primary,
            enabled: said.blocked.is_empty(),
            did: Did::Forward,
        },
    ];
    let did = bar(ui, left, natural, width, &parts, palette, state);
    let height = natural + super::bar_height(&painter, &parts, width, palette) - top;
    (height, did)
}

/// The panel of what was found: the driver's line, then the devices.
#[expect(
    clippy::too_many_arguments,
    reason = "the panel's parts and the frame's state"
)]
fn found_panel(
    ui: &Ui,
    at: Pos2,
    width: f32,
    head: (Icon, egui::Color32, &str),
    driver: &[Item<'_>],
    devices: &[Device],
    palette: &Palette,
    words: &dyn Words,
    state: &mut State,
) -> f32 {
    let ground = panel::ground(ui);
    let head_height = 2.0 + 2.0 * SPACE[3] + line(size::TEXT);
    panel_head(
        ui,
        at.x,
        at.y,
        width,
        Some((head.0, head.1)),
        head.2,
        palette,
    );
    let mut y = at.y + head_height;
    let mut first = true;
    for found in driver {
        y += item(ui, at.x, y, width, found, first, palette);
        first = false;
    }
    for device in devices {
        y += device_item(
            ui, at.x, y, width, device, first, true, palette, words, state,
        );
        first = false;
    }
    let height = y + 1.0 - at.y;
    panel::frame(
        ui,
        ground,
        Rect::from_min_size(at, vec2(width, height)),
        palette,
    );
    super::panel_region(ui, head.2, Rect::from_min_size(at, vec2(width, height)));
    height
}

/// What is said beside the driver's button keeps at least 16 em of the
/// body's 14 px.
const FINDING_LEAST: f32 = 16.0 * size::BODY;

/// A line of what is missing that carries the button installing the driver:
/// the glyph, what is said and the button's column beside
/// it, or under it at the end where what is said would keep less than
/// 16 em, 8 px lower. Drawn where `draw` says; says how tall it
/// stood.
#[expect(
    clippy::too_many_arguments,
    reason = "the line, its warning and the frame's state"
)]
fn driving_item(
    ui: &Ui,
    left: f32,
    top: f32,
    width: f32,
    found: &Item<'_>,
    code: &str,
    first: bool,
    draw: bool,
    palette: &Palette,
    words: &dyn Words,
    state: &mut State,
) -> f32 {
    let painter = ui.painter().clone();
    let content = width - 2.0 - 2.0 * ITEM_X;
    let natural = DriverInstall::natural_width(
        &painter,
        code,
        Place::Setup,
        palette,
        words,
        &state.installing,
    );
    let row = driver_install::row(content, size::BODY, ITEM_GAP, FINDING_LEAST, natural);
    let install = DriverInstall::new(
        &painter,
        code,
        Place::Setup,
        row.column,
        palette,
        words,
        &state.installing,
    );
    let paragraphs: Vec<(Vec<crate::shell::text::Text>, f32, f32)> = found
        .lines
        .iter()
        .enumerate()
        .map(|(index, item_line)| {
            let (face, at, colour) = item_type(index, item_line, palette);
            let (lines, high) = paragraph(&painter, item_line.text, face, at, colour, row.said);
            (lines, at, high)
        })
        .collect();
    let said: f32 = paragraphs
        .iter()
        .enumerate()
        .map(|(index, (_, _, high))| high + if index > 0 { SPACE[0] } else { 0.0 })
        .sum::<f32>()
        .max(line(size::BODY));
    let height = if row.under {
        said + SPACE[3] + install.height()
    } else {
        said.max(install.height())
    };
    let border = if first { 0.0 } else { 1.0 };
    if draw {
        if !first {
            painter.rect_filled(
                snapped(
                    ui,
                    Rect::from_min_size(pos2(left + 1.0, top), vec2(width - 2.0, 1.0)),
                ),
                0.0,
                palette.line_soft,
            );
        }
        let x = left + 1.0 + ITEM_X;
        let y = top + border + ITEM_Y;
        crate::shell::icons::paint(
            ui,
            found.glyph,
            Rect::from_min_size(pos2(x, y + 0.2 * size::BODY), vec2(size::BODY, size::BODY)),
            found.colour,
        );
        let words_x = x + size::BODY + ITEM_GAP;
        let mut at = y;
        for (index, (lines, size_of, _)) in paragraphs.iter().enumerate() {
            if index > 0 {
                at += SPACE[0];
            }
            at += paint(&painter, lines, pos2(words_x, at), *size_of);
        }
        let column_top = if row.under { y + said + SPACE[3] } else { y };
        install.show(
            ui,
            egui::Id::NULL.with(("setup driver install", code)),
            pos2(x + content - row.column, column_top),
            row.column,
            Place::Setup,
            palette,
            state,
        );
    }
    border + 2.0 * ITEM_Y + height
}

/// The paragraphs of a line of what is missing or only read.
fn lines_of(missing: &Missing) -> Vec<ItemLine<'_>> {
    let mut lines = vec![ItemLine::strong(&missing.title)];
    if let Some(why) = &missing.why {
        lines.push(ItemLine::plain(why));
    }
    if let Some(versions) = &missing.versions {
        lines.push(ItemLine::plain(versions));
    }
    if let Some(detail) = &missing.detail {
        lines.push(ItemLine::detail(detail));
    }
    lines
}

#[cfg(test)]
mod tests {
    //! What the step says.

    use serde_json::json;

    use super::*;
    use crate::devices::KnownNames;
    use crate::words::Speech;
    use crate::words::locale::Locale;

    fn speech() -> Speech {
        Speech::new(Locale::restore(Some("de"), None, "de-DE"))
    }

    /// A machine with a processor, an adapter, a drive, an interface and a
    /// port, and a pump only read.
    fn model(info: serde_json::Value, status: Option<serde_json::Value>) -> Model {
        let sensor =
            |id: &str, kind: &str| json!({ "id": id, "kind": kind, "name": id, "unit": "" });
        let layout = Some(
            serde_json::from_value(json!({
                "layout": 1,
                "sensors": [
                    sensor("cpu/0/temp/package", "temperature"),
                    sensor("gpu/nvidia/0/temp/core", "temperature"),
                    sensor("storage/0/temp/composite", "temperature"),
                    sensor("network/0/throughput/in", "throughput"),
                    sensor("lpc/nct6798d/temp/0", "temperature"),
                ],
                "controls": [
                    { "id": "lpc/nct6798d/pwm/0", "name": "pwm/0", "min_duty": 0.0, "supports_zero": true, "stopping_needs_release": false, "writable": true },
                    { "id": "lpc/nct6798d/pwm/1", "name": "Pumpe", "min_duty": 0.0, "supports_zero": true, "stopping_needs_release": false, "writable": false },
                ],
            }))
            .expect("layout"),
        );
        Model {
            connected: true,
            info: Some(serde_json::from_value(info).expect("info")),
            status: status.map(|status| serde_json::from_value(status).expect("status")),
            layout,
            ..Model::default()
        }
    }

    fn info(
        driver: &serde_json::Value,
        warnings: &[&str],
        chip: &serde_json::Value,
    ) -> serde_json::Value {
        json!({
            "service": "0.1.0", "protocol": 1, "driver": driver, "warnings": warnings,
            "chips": [chip],
            "processor": {
                "vendor": "amd", "brand": "AMD Ryzen 7 7800X3D", "family": 25, "model": 97,
                "sensor": "cpu/0/temp/package", "reading": "package",
                "module": { "name": "AMDFamily17", "release": "0.2.11" }, "cores": [],
            },
            "graphics": [{ "vendor": "nvidia", "integrated": false, "prefix": "gpu/nvidia/0", "name": "NVIDIA GeForce RTX 4070", "sensors": { "engines": [] } }],
        })
    }

    fn chip() -> serde_json::Value {
        json!({ "prefix": "lpc/nct6798d", "model": "Nuvoton NCT6798D", "writable": true, "trust": "verified" })
    }

    fn said_of(model: &Model, known: KnownNames) -> Said {
        let speech = speech();
        let machine = Machine::of(model);
        let naming = Naming::new(model.info.as_ref(), known, &*speech);
        said(model, &machine, &naming, &*speech)
    }

    #[test]
    fn a_device_is_called_what_the_service_calls_it() {
        let model = model(info(&json!({ "usable": true }), &[], &chip()), None);
        let mut known = KnownNames::default();
        known
            .drives
            .insert("storage/0".to_owned(), "Samsung SSD 990 PRO".to_owned());
        let said = said_of(&model, known);
        let titles: Vec<&str> = said
            .devices
            .iter()
            .map(|device| device.title.as_str())
            .collect();
        assert!(titles.contains(&"AMD Ryzen 7 7800X3D"));
        assert!(titles.contains(&"NVIDIA GeForce RTX 4070"));
        assert!(titles.contains(&"Samsung SSD 990 PRO"));
        assert!(titles.contains(&"Nuvoton NCT6798D"));
        assert!(!titles.iter().any(|title| title.contains("gpu/nvidia")));
        // Nobody answered for the drive: the class word with the identifier.
        let said = said_of(&model, KnownNames::default());
        let drive = said
            .devices
            .iter()
            .find(|device| device.prefix == "storage/0")
            .expect("drive");
        assert_eq!(drive.detail.as_deref(), Some("storage/0"));
    }

    #[test]
    fn a_port_only_read_stands_apart_from_what_was_not_found() {
        let model = model(info(&json!({ "usable": true }), &[], &chip()), None);
        let said = said_of(&model, KnownNames::default());
        assert_eq!(said.read_only.len(), 1);
        assert_eq!(said.read_only[0].title, "Pumpe");
        assert!(said.missing.iter().all(|missing| missing.title != "Pumpe"));
    }

    #[test]
    fn the_driver_s_line_carries_its_problem_and_its_versions() {
        let speech = speech();
        let missing = model(
            info(
                &json!({ "usable": false, "problem": "PawnIO is not installed" }),
                &["driver_unavailable"],
                &chip(),
            ),
            None,
        );
        let said = said_of(&missing, KnownNames::default());
        assert_eq!(said.missing[0].title, speech.warning("driver_unavailable"));
        assert_eq!(
            said.missing[0].detail.as_deref(),
            Some("PawnIO is not installed")
        );
        assert!(said.driver.is_none());

        let old = model(
            info(
                &json!({ "usable": false, "version": "2.0.1", "installed": "2.1.0.0", "minimum": "2.2.0.0" }),
                &["driver_outdated"],
                &chip(),
            ),
            None,
        );
        let said = said_of(&old, KnownNames::default());
        assert_eq!(said.missing.len(), 1);
        assert_eq!(
            said.missing[0].versions,
            Some(speech.driver_versions("2.1.0.0", "2.2.0.0"))
        );

        let unnamed = model(
            info(
                &json!({ "usable": false, "problem": "PawnIOLib was not found" }),
                &[],
                &chip(),
            ),
            None,
        );
        let said = said_of(&unnamed, KnownNames::default());
        assert_eq!(said.missing[0].title, speech.warning("driver_unavailable"));
    }

    /// A driver too new for this build is its one line, with the
    /// version in its detail, and offers no installation - not beside it and
    /// not as a line of its own: the driver HardwareCockpit carries is older.
    #[test]
    fn a_driver_too_new_is_said_once_and_offers_no_installation() {
        let speech = speech();
        let newer = model(
            info(
                &json!({ "usable": false, "installed": "3.0.0.0", "problem": "PawnIOLib speaks interface 3.0.0, and this build speaks interface 2.x only" }),
                &["driver_too_new"],
                &chip(),
            ),
            None,
        );
        let said = said_of(&newer, KnownNames::default());
        let driver: Vec<&Missing> = said
            .missing
            .iter()
            .filter(|missing| missing.title.contains("Kerneltreiber"))
            .collect();
        assert_eq!(driver.len(), 1, "{:?}", said.missing);
        assert_eq!(driver[0].title, speech.warning("driver_too_new"));
        assert!(
            driver[0]
                .detail
                .as_deref()
                .is_some_and(|detail| detail.contains("3.0.0"))
        );
        assert!(said.missing.iter().all(|missing| missing.install.is_none()));
    }

    /// ADR-0269: a refused library is its one line in the
    /// words of its kind, with the problem that names each part beneath it;
    /// the button stands beside the replaced file and the older library,
    /// and not beside a certificate this build does not know - nor as a
    /// line of its own.
    #[test]
    fn a_refused_library_is_said_once_and_offers_installation_where_it_helps() {
        let speech = speech();
        for (code, problem, install) in [
            (
                "driver_untrusted",
                "PawnIOLib at C:\\Program Files\\PawnIO\\PawnIOLib.dll was refused: it carries no Authenticode signature",
                true,
            ),
            (
                "driver_certificate_new",
                "PawnIOLib at C:\\Program Files\\PawnIO\\PawnIOLib.dll was refused: it is not PawnIO's library as pinned - key \"00\", not \"01\"",
                false,
            ),
            (
                "driver_library_outdated",
                "PawnIOLib at C:\\Program Files\\PawnIO\\PawnIOLib.dll was refused: it is not PawnIO's library as pinned - version 2.1.0.0, older than 2.2.0.0",
                true,
            ),
        ] {
            let refused = model(
                info(
                    &json!({ "usable": false, "installed": "2.2.0.0", "minimum": "2.2.0.0", "problem": problem }),
                    &[code],
                    &chip(),
                ),
                None,
            );
            let said = said_of(&refused, KnownNames::default());
            let driver: Vec<&Missing> = said
                .missing
                .iter()
                .filter(|missing| {
                    missing.title.contains("Kerneltreiber") || missing.title.contains("PawnIO")
                })
                .collect();
            assert_eq!(driver.len(), 1, "{code}: {:?}", said.missing);
            assert_eq!(driver[0].title, speech.warning(code));
            assert_eq!(driver[0].why.as_deref(), speech.warning_why(code), "{code}");
            assert_eq!(driver[0].detail.as_deref(), Some(problem), "{code}");
            assert_eq!(driver[0].versions, None, "{code}");
            assert_eq!(
                driver[0].install.as_deref(),
                install.then_some(code),
                "{code}"
            );
            if !install {
                assert!(said.missing.iter().all(|missing| missing.install.is_none()));
            }
        }
    }

    #[test]
    fn where_the_service_takes_no_fan_over_it_is_said_once_and_does_not_go_on() {
        let speech = speech();
        let model = model(
            info(&json!({ "usable": true }), &["emergency_unarmed"], &chip()),
            None,
        );
        let said = said_of(&model, KnownNames::default());
        assert_eq!(said.blocked, ["emergency_unarmed"]);
        assert!(
            said.missing
                .iter()
                .all(|missing| missing.title != speech.warning("emergency_unarmed"))
        );
        let status = json!({ "regulating": false, "holding": "unguarded", "emergency": false, "emergency_state": "armed", "uptime_s": 1, "cycles": 1 });
        let held = tests::model(info(&json!({ "usable": true }), &[], &chip()), Some(status));
        assert_eq!(said_of(&held, KnownNames::default()).blocked, ["unguarded"]);
        // A data directory the service could not secure (ADR-0221).
        let status = json!({ "regulating": false, "holding": "data_directory_unsafe", "emergency": false, "emergency_state": "armed", "uptime_s": 1, "cycles": 1 });
        let unsafe_folder = tests::model(
            info(
                &json!({ "usable": true }),
                &["data_directory_unsafe"],
                &chip(),
            ),
            Some(status),
        );
        let said = said_of(&unsafe_folder, KnownNames::default());
        assert_eq!(said.blocked, ["data_directory_unsafe"]);
        assert!(
            said.missing
                .iter()
                .all(|missing| missing.title != speech.warning("data_directory_unsafe"))
        );
    }

    #[test]
    fn a_chip_that_waits_for_its_takeover_says_so_and_no_other() {
        let mut waiting = chip();
        waiting["writing"] = json!("unproven");
        waiting["consent"] = json!("awaiting");
        let model = model(info(&json!({ "usable": true }), &[], &waiting), None);
        let said = said_of(&model, KnownNames::default());
        let board = said
            .devices
            .iter()
            .find(|device| device.prefix == "lpc/nct6798d")
            .expect("chip");
        assert_eq!(board.consent.as_deref(), Some("awaiting"));
        assert!(board.writable);
    }
}
