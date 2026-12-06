// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! How the machine stands, the band across the page (ADR-0132), with what
//! the overview works out for it.
//!
//! Its head names the band, the emergency's tag where the rule holds
//! outputs (ADR-0136), the board the grid's values come from and the button
//! that chooses them (ADR-0159). Under it four parts, five where the service
//! reads a battery (ADR-0276), side by side from 900 px of the page and
//! under one another below it:
//!
//! 1. **The warmest reading** of the machine and which sensor it is.
//! 2. **The battery** (ADR-0276, `state/battery.rs`), where the service
//!    reads one: its charge level large with a bar under it, what it is
//!    doing, its time left while it discharges, one line each where there
//!    are several; its label leads to the page "Akku". As narrow as the
//!    warmest reading's part, which its content fits. Beside the warmest
//!    reading while the loop's part keeps as many columns of its cards as
//!    without it and every part its least width, and under it in its
//!    column otherwise, the band's line between them (ADR-0277,
//!    `beside_fits`); under it as well where the parts stand under one
//!    another. None on a desktop.
//! 3. **The service's alarms** (ADR-0105), where there are any: how many
//!    wait to be acknowledged and how many still hold, and the way to the
//!    history. The marks repeat the header's light: the ring of what waits
//!    in the colour of alarm where a high alarm waits and in amber where
//!    only medium ones do, as the light has it (`light_of` in
//!    `shell/light.rs`).
//! 4. **The loop**: while it regulates, one small card per output it holds
//!    (ADR-0165) - name, role, what it follows, its duty as a bow, its speed
//!    and the temperature of its source, and its last hour where the card is
//!    wide enough (ADR-0167); otherwise the sentence that says why it does
//!    not. Before the held cards, and under the sentence where it stands, a
//!    card of its own for each output in trouble - who drives it now, why,
//!    since when and its alarm (ADR-0241, `trouble.rs`,
//!    `state/trouble_card.rs`); an alarm that names an output stands on a
//!    held output's card as well, under its head line. Under it all what the
//!    service says is missing (ADR-0034).
//! 5. **The profile in force** and the switch that changes it (F-042), the
//!    switch to the BIOS and back under it (ADR-0037), and how fast the
//!    loop turns.
//!
//! Under the parts the board's values chosen for it, a tile each.
//!
//! Laid out by hand, measured at 1240 by 760 on 2026-10-30: the head 43 px, the parts
//! from 112.39 for 224.94, an output's card 246.47 by 97.47, the board's
//! tiles 146.83 by 39.23 in six columns.
//!
//! "Alles ans BIOS" and "Regelung wieder aufnehmen" ask nobody, through the
//! window's one handover (`crate::handover`, ADR-0244): handing over is said
//! by a receipt with the way back on it.
//!
//! The warnings about the kernel driver carry the button that installs it
//! (`components/driver_install.rs`, ADR-0013), at the end of the row - what
//! is said keeps 20 em beside it - or under it at the end.
//! Measured under `--mock-driver=outdated` on 2026-11-02: the row 500.95 wide,
//! what is said 244.05 beside the button's column of 233.91, set on the
//! button's baseline 6.69 lower.
//!
//! To a screen reader (`shell/access.rs`) the cards and the board's tiles
//! are lists named by what they are (`regulation_outputs`, `board_values`)
//! that hold what is drawn in them, an output's card a button named by
//! `output_opens` holding what it shows - each figure named before it, the
//! dot on its head line left out -, and the curve it follows a link to
//! that curve on "Profile & Kurven" (ADR-0193, decided on 2026-10-22). The
//! card of an output in trouble is an item of the same list, its button
//! described by the reason.

use std::collections::BTreeSet;

use egui::{
    CornerRadius, CursorIcon, Id, Painter, Pos2, Rect, Sense, Stroke, StrokeKind, Ui, pos2, vec2,
};
use hwcockpit_config::Profile;
use hwcockpit_ipc::{Alarm, Right, SystemStatus};

use super::board::{self, Board, BoardValue, Warmest, board_title_of, warmest_of};
use super::head::{self, Head, Inline};
use super::held::{HeldOutput, Known, Reading, driving_of, held_outputs_of};
use super::hero::{self, CAPS_SPACING, Hero, caps};
use super::metric::{self, Metric};
use super::trouble::{Troubled, alarms_of, troubled_of};
use super::{Cx, Overview, panel};
use super::{board_choice, profile_switch};
use crate::charts::{arc, output};
use crate::components::clipped::Clipped;
use crate::components::driver_install::{self, DriverInstall, Row};
use crate::components::explain;
use crate::components::minor::Minor;
use crate::components::tag::Tag;
use crate::components::value_mark::ValueMark;
use crate::installing::Place;
use crate::look::{self, Palette, mix_oklab, mix_srgb, size};
use crate::quality::last_of;
use crate::requests::{Answer, Reply};
use crate::shell::access::Told;
use crate::shell::focus::{Landing, Ring};
use crate::shell::icons::{self, Icon};
use crate::shell::route::Page;
use crate::shell::text::{Face, Text, baseline_in, line_height, wrapped};
use crate::shell::toasts::Toasts;
use crate::shell::{State, snapped};
use crate::words::Words;

mod battery;
mod trouble_card;

/// From this width of the page the parts stand side by side.
const ROW_FROM: f32 = 900.0;

/// A part's padding: 10 px above, 12 px beside and below in a
/// row; 8 px above and none below under one another, where the
/// first part and the one after the warmest - or after the battery's part
/// under it (ADR-0276) - have 10 px.
const PART_TOP: f32 = look::SPACE[4];
const PART_SIDE: f32 = look::SPACE[5];
const PART_BOTTOM: f32 = look::SPACE[5];
const PART_TOP_STACKED: f32 = look::SPACE[3];

/// The gap between a part's blocks (8 px).
const PART_GAP: f32 = look::SPACE[3];

/// The warmest's width in a row: as wide as it says, between these. The
/// battery's part is as wide (ADR-0276).
const WARMEST_LEAST: f32 = 180.0;
const WARMEST_MOST: f32 = 240.0;

/// The least width of the loop's and the alarms' parts in a row.
const PART_LEAST: f32 = 200.0;

/// The outputs' grid: tracks of at least 184 px, 8 px apart.
const OUTPUT_LEAST: f32 = 184.0;
const OUTPUT_GAP: f32 = look::SPACE[3];

/// An output's card's padding - 6 px above, 10 px beside, 8 px below -, its
/// edge,
/// and the gap between its head line and its body (4 px).
const CARD_TOP: f32 = look::SPACE[2];
const CARD_SIDE: f32 = look::SPACE[4];
const CARD_BOTTOM: f32 = look::SPACE[3];
const CARD_GAP: f32 = look::SPACE[1];

/// The head line's gap (6 px) and the room the dot before what the output is
/// doing takes (3 px and 6 px).
const WHO_GAP: f32 = look::SPACE[2];
const SEP: f32 = 3.0 + look::SPACE[2];

/// The least room what an output is doing keeps on the name's line before
/// it goes under it: the dot's room and 5.5 em at 11.5 px.
const DOING_LEAST: f32 = SEP + 5.5 * size::NOTE;

/// The body's gap (8 px) and the column of figures beside the bow in a
/// wide card (104 px).
const BODY_GAP: f32 = look::SPACE[3];
const FIGURES_WIDE: f32 = 104.0;

/// From this width inside a card its last hour stands beside its figures.
const PAST_FROM: f32 = 328.0;

/// The gap between the two rows of a wide card's body (2 px).
const BODY_ROW_GAP: f32 = look::SPACE[0];

/// The metrics' gap (18 px; they stand on one row in the part, which is as
/// wide as they are) and the choice's (4 px).
const METRICS_GAP: f32 = 18.0;

/// The gap between the metrics' rows where the cycle has gone under the
/// choice (8 px).
const METRICS_ROW_GAP: f32 = look::SPACE[3];
const CHOICE_GAP: f32 = look::SPACE[1];

/// The board's grid: tiles of at least 140 px, 10 px between rows and
/// 14 px between columns, padded 10 px above, 12 px beside and below.
const TILE_LEAST: f32 = 140.0;
const TILE_ROW_GAP: f32 = look::SPACE[4];
const TILE_GAP: f32 = look::SPACE[6];
const BOARD_TOP: f32 = look::SPACE[4];
const BOARD_SIDE: f32 = look::SPACE[5];
const BOARD_BOTTOM: f32 = look::SPACE[5];

/// A tile's glyph: an em of the body's 14 px.
const GLYPH: f32 = size::BODY;

/// What the band keeps from frame to frame.
#[derive(Debug, Clone, Default)]
pub(crate) struct Kept {
    /// Whether the list of the board's choices stands (`choosing`).
    pub(crate) choosing: bool,
    /// The list of choices.
    pub(crate) choice: board_choice::Kept,
    /// The profile switch.
    pub(crate) switch: profile_switch::Kept,
}

/// One card of the loop's part, with the alarms of the list that name its
/// output (`Card`).
struct Card {
    shown: Shown,
    alarms: Vec<Alarm>,
}

/// What a card is of: an output in trouble (ADR-0241), or one held
/// (ADR-0165).
enum Shown {
    Trouble(Troubled),
    Held(HeldOutput),
}

#[cfg(test)]
thread_local! {
    /// How often [`Band::of`] has worked the band out on this thread, for
    /// the case that holds it to once a frame.
    static BANDS_BUILT: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// Everything the band says this cycle, worked out once per frame and
/// handed to its height, its drawing and the hour's charts.
pub(super) struct Band {
    warmest: Option<Warmest>,
    /// The batteries the service reads, none on a desktop (ADR-0276).
    batteries: Vec<battery::Battery>,
    status: Option<SystemStatus>,
    doing: String,
    profile: Option<String>,
    connected: bool,
    can_operate: bool,
    warnings: Vec<String>,
    versions: Option<String>,
    /// Where a press of "Treiber installieren" stands.
    installing: crate::installing::Installing,
    /// The outputs' cards (`cards`): those in trouble first, whether or not
    /// the loop regulates (ADR-0241), then those held where it regulates
    /// (ADR-0165), each with the alarms that name its output.
    cards: Vec<Card>,
    /// Whether the loop's sentence stands: wherever no held output's card
    /// does.
    sentence: bool,
    board: Board,
    title: Option<String>,
    trust: Option<String>,
    profiles: Vec<Profile>,
    active: Option<String>,
    cycle: Option<(String, String)>,
    waiting: usize,
    /// How many of those that wait are high: the light is red while one
    /// is, and amber where only medium ones wait.
    waiting_high: usize,
    open: usize,
    /// What the emergency's tag says behind its mark: the processor's rule
    /// and its exit, or the devices whose own rules alone hold it with the
    /// exit of one (ADR-0253; `active_why` in `emergency.rs`).
    emergency_why: String,
}

impl Band {
    #[expect(
        clippy::too_many_lines,
        reason = "what the overview works out for the band, in its order"
    )]
    pub(super) fn of(cx: &Cx<'_>, words: &dyn Words) -> Self {
        #[cfg(test)]
        BANDS_BUILT.with(|built| built.set(built.get() + 1));
        let model = cx.model;
        let info = model.info.as_ref();
        let status = model.status.clone();
        let stored = model
            .profiles
            .as_ref()
            .and_then(|profiles| profiles.stored.as_ref())
            .map(|stored| &stored.0.config);
        let board = Board::of(model, words);
        let names = model
            .profiles
            .as_ref()
            .map(|profiles| profiles.chosen.names.clone())
            .unwrap_or_default();
        let chosen: BTreeSet<String> = board.chosen.iter().cloned().collect();
        let warmest = warmest_of(
            &model.sensors,
            &model.now,
            (!board.values.is_empty()).then_some(&chosen),
            &names,
        );
        let doing = match &status {
            None => words.not_known().to_owned(),
            Some(status) if status.regulating => words.regulating().to_owned(),
            Some(status) => words.holding(status.holding.as_deref()),
        };
        let profile = model
            .profiles
            .as_ref()
            .and_then(|profiles| profiles.active_name().map(str::to_owned))
            .or_else(|| {
                status
                    .as_ref()
                    .and_then(|status| status.active_profile.clone())
            });
        let connection = model.connection.as_ref();
        let connected = model.connected;
        let can_operate =
            connection.is_some_and(|connection| connection.rights.contains(&Right::Operate));
        let controls = model
            .layout
            .as_ref()
            .map(|layout| layout.controls.as_slice())
            .unwrap_or_default();
        let regulating = status.as_ref().is_some_and(|status| status.regulating);
        // The alarms as the header's list shows them, with what this window
        // acknowledged applied (`shell/messages.rs`): those that name an
        // output stand on its card.
        let alarms = crate::alarms::listed(model, cx.state.messages.acknowledged());
        let mut cards = Vec::new();
        if let Some((held, left)) = driving_of(controls, model.controls.as_deref()) {
            let known = Known {
                names: model
                    .profiles
                    .as_ref()
                    .map(|profiles| profiles.control_names.clone())
                    .unwrap_or_default(),
                roles: stored
                    .map(|config| {
                        config
                            .controls
                            .iter()
                            .filter_map(|(id, control)| {
                                let role = crate::presets::role_word(control.role?);
                                Some((id.clone(), role.to_owned()))
                            })
                            .collect()
                    })
                    .unwrap_or_default(),
                tachometers: model
                    .profiles
                    .as_ref()
                    .map(|profiles| profiles.paired.clone())
                    .unwrap_or_default(),
            };
            let assignments = stored
                .and_then(|config| {
                    config
                        .profiles
                        .iter()
                        .find(|profile| Some(&profile.id) == config.active_profile.as_ref())
                })
                .map(|profile| profile.assignments.clone())
                .unwrap_or_default();
            let curves = stored
                .map(|config| config.curves.as_slice())
                .unwrap_or_default();
            let read = Reading {
                sensors: &model.sensors,
                now: &model.now,
                qualities: &model.qualities,
                controls: model.controls.as_deref(),
            };
            // The outputs in trouble stand where the loop does not regulate
            // as well: they are about the outputs, not the loop (ADR-0241).
            cards.extend(
                troubled_of(&left, &assignments, curves, &read, &known, words)
                    .into_iter()
                    .map(|troubled| Card {
                        alarms: alarms_of(&alarms, &troubled.control.id),
                        shown: Shown::Trouble(troubled),
                    }),
            );
            if regulating {
                let span = cx.small_span();
                let hour_of = |id: &str| model.record.readings(id).spanned(span);
                let frozen = status
                    .as_ref()
                    .map(|status| status.frozen.clone())
                    .unwrap_or_default();
                cards.extend(
                    held_outputs_of(
                        &held,
                        &assignments,
                        curves,
                        controls,
                        &read,
                        &known,
                        &hour_of,
                        &frozen,
                        words,
                    )
                    .into_iter()
                    .map(|held| Card {
                        alarms: alarms_of(&alarms, &held.control.id),
                        shown: Shown::Held(held),
                    }),
                );
            }
        }
        let sentence = !cards
            .iter()
            .any(|card| matches!(card.shown, Shown::Held(_)));
        let chip = info.and_then(|info| info.chips.first());
        let title = info.and_then(|info| {
            let board = info.board.as_ref();
            board_title_of(
                board.and_then(|board| board.maker.as_deref()),
                board.and_then(|board| board.product.as_deref()),
                chip,
            )
        });
        let versions = info.and_then(|info| {
            let driver = &info.driver;
            Some(words.driver_versions(driver.installed.as_deref()?, driver.minimum.as_deref()?))
        });
        let alarms = status
            .as_ref()
            .map(|status| status.alarms.as_slice())
            .unwrap_or_default();
        let unacknowledged =
            |state: &str| state == "active_unacknowledged" || state == "cleared_unacknowledged";
        let waiting = alarms
            .iter()
            .filter(|alarm| unacknowledged(&alarm.state))
            .count();
        let waiting_high = alarms
            .iter()
            .filter(|alarm| unacknowledged(&alarm.state) && alarm.priority == "high")
            .count();
        let open = alarms
            .iter()
            .filter(|alarm| {
                alarm.state != "cleared_unacknowledged" && !unacknowledged(&alarm.state)
            })
            .count();
        #[expect(
            clippy::cast_precision_loss,
            reason = "seconds and cycles of a service's run"
        )]
        let cycle = status.as_ref().map(|status| {
            (
                words
                    .cycle_every(status.uptime_s as f64, status.cycles as f64)
                    .unwrap_or_else(|| crate::words::shared::MISSING.to_owned()),
                words.cycles_said(status.cycles),
            )
        });
        // The batteries as the battery's page says them (ADR-0276).
        let batteries = crate::battery::battery_views(
            crate::battery::batteries_of(info),
            |id| cx.look.now(Some(id)),
            words,
        )
        .into_iter()
        .map(battery::Battery::of)
        .collect();
        Self {
            warmest,
            batteries,
            doing,
            profile,
            connected,
            can_operate,
            warnings: info.map(|info| info.warnings.clone()).unwrap_or_default(),
            versions,
            installing: cx.state.installing.clone(),
            cards,
            sentence,
            title: (!board.values.is_empty()).then_some(title).flatten(),
            trust: chip.map(|chip| chip.trust.clone()),
            board,
            profiles: stored
                .map(|config| config.profiles.clone())
                .unwrap_or_default(),
            active: stored.and_then(|config| config.active_profile.clone()),
            cycle,
            waiting,
            waiting_high,
            open,
            emergency_why: crate::emergency::active_why(model, words),
            status,
        }
    }

    /// Whether "Quittieren" on a card can be pressed now: a connection, the
    /// right "Bedienen", and no acknowledgement on its way
    /// (`acknowledgeable`).
    fn acknowledgeable(&self, state: &State) -> bool {
        self.connected && self.can_operate && !state.messages.busy()
    }

    /// Whether everything is with the BIOS by request (`released`).
    fn released(&self) -> bool {
        self.status
            .as_ref()
            .and_then(|status| status.holding.as_deref())
            == Some("released")
    }

    /// Whether the machine has an output to hand over
    /// (`crate::processor::nothing_to_control`).
    fn offers_handing(&self) -> bool {
        !matches!(
            self.status
                .as_ref()
                .and_then(|status| status.holding.as_deref()),
            Some("no_control" | "no_writable_control")
        )
    }

    /// The board's values the system state leaves out, which the hour's
    /// charts leave out as well (ADR-0159).
    pub(super) fn barred(&self) -> BTreeSet<String> {
        self.board.barred()
    }

    /// Why the board's list may not change anything (`locked`).
    fn locked<'a>(&self, words: &'a dyn Words) -> Option<&'a str> {
        if !self.can_operate {
            Some(words.needs_operate_board())
        } else if !self.connected {
            Some(words.setting_needs_service())
        } else {
            None
        }
    }
}

/// How tall the band comes out at `width`, its frame included.
pub(super) fn height(ui: &Ui, width: f32, band: &Band, cx: &Cx<'_>) -> f32 {
    let speech = cx.state.speech;
    lay(ui.painter(), width, band, &cx.palette, &*speech, cx.now).height
}

/// The parts the band lays out at `width` for what the tests' window holds
/// now, in their order, each by its name: for the cases that ask which
/// parts the band shows.
#[cfg(test)]
#[cfg(feature = "mock")]
pub(super) fn parts_of(window: &mut crate::testing::Window, width: f32) -> Vec<&'static str> {
    let painter = Painter::new(
        window.ctx().clone(),
        egui::LayerId::background(),
        Rect::EVERYTHING,
    );
    let model = &window.model;
    let speech = window.state.speech;
    let cx = Cx {
        model,
        look: super::figures::Lookup::of(model),
        palette: window.state.palette(),
        now: model.clock.now_ms(),
        state: &mut window.state,
        drives: Vec::new(),
        interfaces: Vec::new(),
    };
    let band = Band::of(&cx, &*speech);
    lay(&painter, width, &band, &cx.palette, &*speech, cx.now)
        .parts
        .iter()
        .map(|(part, _)| part.name())
        .collect()
}

/// An answer of the service to one of the band's questions.
pub(crate) fn answered(
    kept: &mut Kept,
    reply: Reply,
    answer: &Answer,
    requests: &mut crate::requests::Requests,
    toasts: &mut Toasts,
    now: f64,
    words: &dyn Words,
) {
    match reply {
        Reply::Activated => {
            profile_switch::answered(&mut kept.switch, answer, requests, toasts, now, words);
        }
        Reply::ActivatedRead => profile_switch::read(&mut kept.switch, answer, toasts, now, words),
        Reply::BoardStored => board_choice::answered(&mut kept.choice, answer, words),
        _ => {}
    }
}

/// One part of the row, laid out.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Part {
    Warmest,
    /// The battery's (ADR-0276).
    Battery,
    Alarms,
    Loop,
    Running,
}

impl Part {
    /// The part by its name, for the tests that ask where it stands.
    #[cfg(test)]
    #[cfg(feature = "mock")]
    fn name(self) -> &'static str {
        match self {
            Self::Warmest => "warmest",
            Self::Battery => "battery",
            Self::Alarms => "alarms",
            Self::Loop => "loop",
            Self::Running => "running",
        }
    }

    /// Whether it is a big reading, padded by itself and with a line under
    /// it where the parts stand under one another: the warmest reading's
    /// part and the battery's (ADR-0276).
    fn big(self) -> bool {
        matches!(self, Self::Warmest | Self::Battery)
    }
}

/// The band laid out at a width.
struct Laid {
    height: f32,
    head: f32,
    /// Each part's place, from the band's top left inside its frame.
    parts: Vec<(Part, Rect)>,
    /// The parts' height.
    parts_height: f32,
    row: bool,
    /// The outputs' cards: their columns and each row's height.
    outputs: Option<(usize, f32, Vec<f32>)>,
    board: f32,
    /// How wide the battery's part is in the row - beside the warmest
    /// reading or under it (ADR-0277) -, which its bar keeps where the parts
    /// stand under one another (ADR-0276).
    battery: f32,
}

#[expect(
    clippy::too_many_lines,
    reason = "the band's parts, in the document's order"
)]
fn lay(
    painter: &Painter,
    width: f32,
    band: &Band,
    palette: &Palette,
    words: &dyn Words,
    now: u64,
) -> Laid {
    let inner = width - 2.0;
    let head = head::height(
        painter,
        inner,
        &head_of(painter, band, palette, words),
        palette,
    );
    let row = width >= ROW_FROM;
    let mut parts: Vec<Part> = Vec::new();
    if band.warmest.is_some() {
        parts.push(Part::Warmest);
    }
    // The battery's part right after the warmest reading, where there is a
    // battery (ADR-0276).
    if !band.batteries.is_empty() {
        parts.push(Part::Battery);
    }
    if band.waiting > 0 || band.open > 0 {
        parts.push(Part::Alarms);
    }
    parts.push(Part::Loop);
    parts.push(Part::Running);
    let running_content = running_width(painter, band, palette, words);
    let warmest_content = band.warmest.as_ref().map_or(0.0, |warmest| {
        hero_width(painter, &warmest_hero(band, warmest, words), palette, words)
    });
    let warmest = if band.warmest.is_some() {
        warmest_content.clamp(WARMEST_LEAST, WARMEST_MOST)
    } else {
        0.0
    };
    // As narrow as the warmest reading's part, which its content fits
    // (ADR-0276): wider only where its content would not fit, and
    // where there is no warmest reading as wide as it says, between the same
    // bounds.
    let battery_wide = if band.batteries.is_empty() {
        0.0
    } else {
        warmest.max(
            battery::width(painter, &band.batteries, palette, words)
                .clamp(WARMEST_LEAST, WARMEST_MOST),
        )
    };
    let mut placed: Vec<(Part, Rect)> = Vec::new();
    let mut outputs = None;
    let parts_height;
    if row {
        // Side by side, a pixel of `line_soft` between. The battery's part
        // beside the warmest reading where that costs the loop none of its
        // cards' columns and no part its least width, under it in its
        // column otherwise (ADR-0277); first where there is no warmest
        // reading to stand under.
        let has_battery = !band.batteries.is_empty();
        let beside = has_battery
            && (band.warmest.is_none()
                || beside_fits(
                    inner,
                    &parts,
                    (warmest, battery_wide),
                    running_content + 2.0 * PART_SIDE,
                    running_least(painter, band, palette, words) + 2.0 * PART_SIDE,
                    band.cards.len(),
                ));
        let under = has_battery && !beside;
        let in_row: Vec<Part> = parts
            .iter()
            .copied()
            .filter(|part| *part != Part::Battery || beside)
            .collect();
        // The warmest reading's column: as wide as its part, which the
        // battery's under it fits.
        let column = if under { battery_wide } else { warmest };
        let fixed = column + if beside { battery_wide } else { 0.0 };
        // What the battery leaves of the row the alarms and the loop share:
        // the loop's part keeps the rest (ADR-0276).
        let (each, running) = shares(inner, &in_row, fixed, running_content + 2.0 * PART_SIDE);
        let mut x = 0.0;
        let mut heights = Vec::new();
        for part in &in_row {
            let wide = match part {
                Part::Warmest => column,
                Part::Battery => battery_wide,
                Part::Running => running,
                Part::Alarms | Part::Loop => each,
            };
            let (content, laid_outputs) =
                part_content(painter, *part, wide, band, palette, words, now);
            if laid_outputs.is_some() {
                outputs = laid_outputs;
            }
            let mut height = if part.big() {
                content
            } else {
                PART_TOP + content + PART_BOTTOM
            };
            placed.push((*part, Rect::from_min_size(pos2(x, 0.0), vec2(wide, 0.0))));
            if *part == Part::Warmest && under {
                // The battery's part under the warmest reading, in its
                // column and at its width, the band's line between the two
                // (ADR-0277): the warmest reading keeps its own height, and
                // the battery's part reaches down to the row's foot.
                if let Some((_, rect)) = placed.last_mut() {
                    rect.max.y = content;
                }
                let (battery, _) =
                    part_content(painter, Part::Battery, wide, band, palette, words, now);
                placed.push((
                    Part::Battery,
                    Rect::from_min_size(pos2(x, content + 1.0), vec2(wide, 0.0)),
                ));
                height = content + 1.0 + battery;
            }
            heights.push(height);
            x += wide + 1.0;
        }
        parts_height = heights.iter().copied().fold(0.0, f32::max);
        for (part, rect) in &mut placed {
            let kept = under && *part == Part::Warmest;
            if !kept {
                rect.max.y = parts_height;
            }
        }
    } else {
        // One under the other, the warmest with a line under it, and the
        // battery's part under it with a line of its own (ADR-0276, point
        // 6).
        let mut y = 0.0;
        let mut after_warmest = true;
        for part in &parts {
            let (content, laid_outputs) =
                part_content(painter, *part, inner, band, palette, words, now);
            if laid_outputs.is_some() {
                outputs = laid_outputs;
            }
            let height = if part.big() {
                after_warmest = true;
                content + 1.0
            } else {
                let top = if after_warmest {
                    PART_TOP
                } else {
                    PART_TOP_STACKED
                };
                after_warmest = false;
                top + content
            };
            placed.push((
                *part,
                Rect::from_min_size(pos2(0.0, y), vec2(inner, height)),
            ));
            y += height;
        }
        parts_height = y + PART_BOTTOM;
    }
    let board = board_height(painter, inner, band, palette, words);
    Laid {
        height: 2.0 + head + parts_height + board,
        head,
        parts: placed,
        parts_height,
        row,
        outputs,
        board,
        battery: battery_wide,
    }
}

/// What a row of `parts` gives the alarms' and the loop's parts each, and
/// the running part, once `fixed` - the warmest reading's column and the
/// battery's part beside it - and the lines between are taken: the running
/// part as wide as it says, `running`, and the alarms and the loop sharing
/// the rest; where they would be narrower than `PART_LEAST`, they keep it
/// and the running part has what is left.
fn shares(inner: f32, parts: &[Part], fixed: f32, running: f32) -> (f32, f32) {
    #[expect(clippy::cast_precision_loss, reason = "five parts")]
    let between = parts.len().saturating_sub(1) as f32;
    #[expect(clippy::cast_precision_loss, reason = "two parts at most")]
    let flexible = parts
        .iter()
        .filter(|part| matches!(part, Part::Alarms | Part::Loop))
        .count()
        .max(1) as f32;
    let available = inner - between - fixed;
    let each = (available - running) / flexible;
    if each < PART_LEAST {
        (PART_LEAST, (available - PART_LEAST * flexible).max(0.0))
    } else {
        (each, running)
    }
}

/// Whether the battery's part stands beside the warmest reading in a row
/// of `parts`, the battery's among them (ADR-0277): while, with it, the
/// loop's part keeps as many columns of its `cards` as it has without it,
/// and every part keeps its least width - the warmest reading's and the
/// battery's their own (`widths`), the alarms' and the loop's `PART_LEAST`,
/// the running part's `least`, with the cycle under the profile.
fn beside_fits(
    inner: f32,
    parts: &[Part],
    (warmest, battery): (f32, f32),
    running: f32,
    least: f32,
    cards: usize,
) -> bool {
    let without: Vec<Part> = parts
        .iter()
        .copied()
        .filter(|part| *part != Part::Battery)
        .collect();
    let (each_with, running_with) = shares(inner, parts, warmest + battery, running);
    let (each_without, _) = shares(inner, &without, warmest, running);
    let columns = |each: f32| output_columns(each - 2.0 * PART_SIDE, cards);
    columns(each_with) == columns(each_without) && running_with + 0.01 >= least
}

/// The head as the band says it.
fn head_of<'a>(
    painter: &Painter,
    band: &'a Band,
    palette: &Palette,
    words: &'a dyn Words,
) -> Head<'a> {
    let mut badges = Vec::new();
    if band.status.as_ref().is_some_and(|status| status.emergency) {
        let tag = emergency_tag(painter, palette, words);
        let glyph = explain::glyph(size::BODY);
        let height = tag.height().max(glyph);
        badges.push(Inline::of(
            tag.width() + look::SPACE[1] + glyph,
            height,
            (height - tag.height()) / 2.0 + tag.baseline(),
        ));
    }
    if !band.board.values.is_empty()
        && let Some(tag) = trust_tag(painter, band, palette, words)
    {
        badges.push(Inline::of(tag.width(), tag.height(), tag.baseline()));
    }
    let actions = if band.board.values.is_empty() {
        Vec::new()
    } else {
        let button = Minor::new(painter, words.board_choose(), palette);
        vec![Inline::of(
            button.width(),
            Minor::height(),
            Minor::baseline(),
        )]
    };
    Head {
        name: words.system_state(),
        // The machine as a whole: the overview's own glyph, the side bar's.
        glyph: Some(Page::Overview.glyph()),
        page: None,
        aside: band.title.as_deref(),
        why: None,
        badges,
        actions,
        mono: false,
        ..Head::default()
    }
}

/// The emergency's tag: an edge in `bad`, a field
/// tinted with it, the word in `ink`.
fn emergency_tag(painter: &Painter, palette: &Palette, words: &dyn Words) -> Tag {
    // The field a background, `Canvas` in a contrast theme
    // (`Palette::tint`).
    Tag::new(painter, words.emergency(), palette.ink, palette.bad).filled(palette.tint(
        mix_srgb(palette.bad, 0.22, palette.bg_panel),
        palette.bg_panel,
    ))
}

/// The trust marking of the board's chip, where its level has a word.
fn trust_tag(
    painter: &Painter,
    band: &Band,
    palette: &Palette,
    words: &dyn Words,
) -> Option<crate::components::trust_tag::TrustTag> {
    crate::components::trust_tag::TrustTag::new(
        painter,
        band.trust.as_deref(),
        true,
        None,
        palette,
        words,
    )
}

/// The warmest as a big reading.
fn warmest_hero<'a>(_band: &Band, warmest: &'a Warmest, words: &'a dyn Words) -> Hero<'a> {
    Hero {
        name: words.warmest_value(),
        value: Some(warmest.value),
        kind: "temperature",
        note: Some(&warmest.name),
        quality: None,
        last: true,
    }
}

/// How wide a big reading wants to be: its widest line and its padding.
fn hero_width(painter: &Painter, hero: &Hero<'_>, palette: &Palette, words: &dyn Words) -> f32 {
    let name = caps(painter, hero.name, palette).width();
    let figure = hero.value.map_or(0.0, |value| {
        Text::new(
            painter,
            &words.reading(Some(value), hero.kind),
            Face::Mono,
            size::BIG,
            0.0,
            palette.ink,
        )
        .width()
            + 5.0
            + Text::new(
                painter,
                &words.unit(hero.kind, Some(value)),
                Face::Body,
                size::SMALL,
                0.0,
                palette.ink,
            )
            .width()
    });
    let note = hero.note.map_or(0.0, |note| {
        Text::new(painter, note, Face::Body, size::SMALL, 0.0, palette.ink).width()
    });
    name.max(figure).max(note) + 2.0 * look::SPACE[5]
}

/// A part's content height at its width, and the outputs' grid where the
/// part is the loop's and holds cards.
fn part_content(
    painter: &Painter,
    part: Part,
    width: f32,
    band: &Band,
    palette: &Palette,
    words: &dyn Words,
    now: u64,
) -> (f32, Option<(usize, f32, Vec<f32>)>) {
    let inner = width - 2.0 * PART_SIDE;
    match part {
        Part::Warmest => (
            band.warmest.as_ref().map_or(0.0, |warmest| {
                hero::height(
                    painter,
                    &warmest_hero(band, warmest, words),
                    now,
                    palette,
                    words,
                )
            }),
            None,
        ),
        Part::Battery => (
            battery::height(painter, &band.batteries, now, palette, words),
            None,
        ),
        Part::Alarms => (alarms_height(painter, inner, band, palette, words), None),
        Part::Loop => {
            let mut height = 0.0;
            let mut grid = None;
            if band.sentence {
                height += loop_sentence(painter, inner, band, palette, words).height;
            }
            if !band.cards.is_empty() {
                // Under the sentence where it stands: the outputs in trouble
                // where nothing is regulated (ADR-0241).
                if band.sentence {
                    height += PART_GAP;
                }
                let (columns, each, rows) =
                    outputs_grid(painter, inner, &band.cards, palette, words);
                #[expect(clippy::cast_precision_loss, reason = "a few rows")]
                let gaps = OUTPUT_GAP * rows.len().saturating_sub(1) as f32;
                height += rows.iter().sum::<f32>() + gaps;
                grid = Some((columns, each, rows));
            }
            let warnings = warnings_height(painter, inner, band, palette, words);
            if warnings > 0.0 {
                height += PART_GAP + warnings;
            }
            (height, grid)
        }
        Part::Running => (running_height(painter, inner, band, palette, words), None),
    }
}

/// How many of `count` outputs' cards stand to a row at `width`: as many
/// of at least 184 px as fit, one at the least.
fn output_columns(width: f32, count: usize) -> usize {
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "a handful of columns"
    )]
    let fits = (((width + OUTPUT_GAP) / (OUTPUT_LEAST + OUTPUT_GAP)).floor() as usize).max(1);
    fits.min(count).max(1)
}

/// The outputs' grid at a width: how many to a row, each card's width and
/// each row's height: as many of at least 184 px as fit, sharing the
/// width.
fn outputs_grid(
    painter: &Painter,
    width: f32,
    cards: &[Card],
    palette: &Palette,
    words: &dyn Words,
) -> (usize, f32, Vec<f32>) {
    let columns = output_columns(width, cards.len());
    #[expect(clippy::cast_precision_loss, reason = "a handful of columns")]
    let each = (width - OUTPUT_GAP * (columns - 1) as f32) / columns as f32;
    let rows = cards
        .chunks(columns)
        .map(|row| {
            row.iter()
                .map(|card| match &card.shown {
                    Shown::Held(output) => {
                        card_height(painter, each, output, &card.alarms, palette, words)
                    }
                    Shown::Trouble(troubled) => {
                        trouble_card::height(painter, each, troubled, &card.alarms, palette, words)
                    }
                })
                .fold(0.0, f32::max)
        })
        .collect();
    (columns, each, rows)
}

/// An output's head line laid out in a card's inner width: whether what it
/// is doing goes under the name.
fn who_wraps(
    painter: &Painter,
    inner: f32,
    output: &HeldOutput,
    palette: &Palette,
    words: &dyn Words,
) -> bool {
    if output.curve.is_none() && output.doing.is_none() {
        return false;
    }
    head_width(
        painter,
        &output.name,
        output.role.as_deref(),
        palette,
        words,
    ) + WHO_GAP
        + DOING_LEAST
        > inner + 0.01
}

/// How wide an output's name and its role's tag stand on a card's head
/// line, before what follows them.
fn head_width(
    painter: &Painter,
    name: &str,
    role: Option<&str>,
    palette: &Palette,
    words: &dyn Words,
) -> f32 {
    let name = Text::new(painter, name, Face::Semibold, size::TEXT, 0.0, palette.ink).width();
    let role = role.map_or(0.0, |role| {
        WHO_GAP + Tag::plain(painter, words.role_name(role), palette).width()
    });
    name + role
}

/// The height of a figure's line in a card (12 px of the mono
/// face in the body's 1.45).
fn figure_line() -> f32 {
    line_height(size::TEXT)
}

/// The readings' column: at least two figures and a note high.
fn readings_least() -> f32 {
    ((look::LINE_HEIGHT * (2.0 * size::TEXT + size::NOTE) + 2.0) * 64.0).floor() / 64.0
}

/// How tall a held output's card comes out at a width: its alarms, where
/// any names it, between its head line and its body (ADR-0241).
fn card_height(
    painter: &Painter,
    width: f32,
    output: &HeldOutput,
    alarms: &[Alarm],
    palette: &Palette,
    words: &dyn Words,
) -> f32 {
    let inner = width - 2.0 * (CARD_SIDE + 1.0);
    let who = if who_wraps(painter, inner, output, palette, words) {
        look::TARGET + line_height(size::NOTE)
    } else {
        look::TARGET
    };
    let wide = inner >= PAST_FROM && output.spark.is_some();
    let body = readings_height(output).max(arc::SIZE / 2.0)
        + if wide {
            BODY_ROW_GAP + times_line()
        } else {
            0.0
        };
    let marked = trouble_card::marked_of(painter, inner, alarms, palette, words);
    let alarms = if marked.is_empty() {
        0.0
    } else {
        trouble_card::marked_height(&marked) + BODY_GAP
    };
    2.0 + CARD_TOP + who + CARD_GAP + alarms + body + CARD_BOTTOM
}

/// The line of the times under a card's hour (10.5 px in 1.2).
fn times_line() -> f32 {
    (size::CAPS * 1.2 * 64.0).floor() / 64.0
}

/// How tall the readings' column is.
fn readings_height(output: &HeldOutput) -> f32 {
    let mut height = figure_line();
    if output.source.note.is_some() {
        height += 1.0 + figure_line() + 1.0 + line_height(size::NOTE);
    }
    height.max(readings_least())
}

/// The alarms' part's content height.
fn alarms_height(
    painter: &Painter,
    width: f32,
    band: &Band,
    palette: &Palette,
    words: &dyn Words,
) -> f32 {
    let lines = alarm_lines(band, words);
    #[expect(clippy::cast_precision_loss, reason = "two lines")]
    let list = line_height(size::TEXT) * lines.len() as f32
        + look::SPACE[1] * (lines.len().saturating_sub(1) as f32);
    let (where_height, _) = where_lay(painter, width, palette, words);
    list + look::SPACE[1] + where_height
}

/// The alarms' lines: how many wait, how many hold.
fn alarm_lines(band: &Band, words: &dyn Words) -> Vec<(bool, String)> {
    let mut lines = Vec::new();
    if band.waiting > 0 {
        lines.push((true, words.overview_alarms_waiting(band.waiting)));
    }
    if band.open > 0 {
        lines.push((false, words.overview_alarms_open(band.open)));
    }
    lines
}

/// The sentence under the alarms and the button beside it or under it
/// (wrapping, 4 px between rows, 10 px between the
/// two): the height, and the sentence's lines with where the button stands.
fn where_lay(
    painter: &Painter,
    width: f32,
    palette: &Palette,
    words: &dyn Words,
) -> (f32, (Vec<Text>, Pos2)) {
    let note = line_height(size::NOTE);
    let button = Minor::new(painter, words.open_events(), palette);
    let whole = Text::new(
        painter,
        words.overview_alarms_where(),
        Face::Body,
        size::NOTE,
        0.0,
        palette.ink_faint,
    );
    if whole.width() + look::SPACE[4] + button.width() <= width + 0.01 {
        // One row, aligned on the baselines: the sentence's line stands as
        // far down as the button's word.
        let line_top = Minor::baseline() - whole.baseline_in(note);
        let x = whole.width() + look::SPACE[4];
        return (
            Minor::height().max(line_top + note),
            (vec![whole], pos2(x, line_top)),
        );
    }
    let lines = wrapped(
        painter,
        words.overview_alarms_where(),
        Face::Body,
        size::NOTE,
        palette.ink_faint,
        width,
        0.0,
    );
    #[expect(clippy::cast_precision_loss, reason = "a few lines")]
    let sentence = note * lines.len() as f32;
    let height = sentence + look::SPACE[1] + Minor::height();
    (height, (lines, pos2(0.0, sentence + look::SPACE[1])))
}

/// The dot before each warning (7 px) and the gap after it (8 px).
const DOT: f32 = 7.0;
const DOT_GAP: f32 = look::SPACE[3];

/// How much taller a line comes out with the mark that opens a warning's
/// reason in it: measured 0.78 px on 2026-11-02, a line of 17.4 standing 18.19.
const MARK_EXTRA: f32 = 0.78;

/// What is said beside the driver's button keeps at least 20 em of the
/// text's 12 px.
const SAID_LEAST: f32 = 20.0 * size::TEXT;

/// One warning of the list, laid out.
struct WarningRow {
    lines: Vec<Text>,
    versions: Option<Text>,
    why: bool,
    /// The button that installs the driver, beside a warning about it in
    /// the list of warnings, and the row's shape round it.
    install: Option<(DriverInstall, Row)>,
}

impl WarningRow {
    /// How tall what is said stands: its lines, the mark's extra, the
    /// versions under it.
    fn said_height(&self) -> f32 {
        let line = line_height(size::TEXT);
        #[expect(clippy::cast_precision_loss, reason = "a few lines")]
        let said = line * self.lines.len() as f32;
        said + if self.why { MARK_EXTRA } else { 0.0 }
            + self
                .versions
                .as_ref()
                .map_or(0.0, |_| look::SPACE[0] + line_height(size::SMALL))
    }

    /// How far what is said stands under the row's top: set on the
    /// baseline of the button beside it, whose shield's foot lies lower
    /// than the sentence's first baseline.
    fn said_drop(&self) -> f32 {
        match &self.install {
            Some((_, row)) if !row.under => {
                driver_install::baseline()
                    - baseline_in(Face::Body, size::TEXT, line_height(size::TEXT))
            }
            _ => 0.0,
        }
    }

    /// How tall the row stands.
    fn height(&self) -> f32 {
        let said = self.said_height();
        match &self.install {
            None => said,
            Some((install, row)) if row.under => said + look::SPACE[2] + install.height(),
            Some((install, _)) => install.height().max(self.said_drop() + said),
        }
    }
}

/// The warnings' list: each sentence beside its dot, wrapped
/// in what is left of the part - and beside the driver's two the button
/// that installs it, at the end of the row or under it at the end
/// (`components/driver_install.rs`).
fn warning_lines(
    painter: &Painter,
    width: f32,
    band: &Band,
    palette: &Palette,
    words: &dyn Words,
) -> Vec<WarningRow> {
    band.warnings
        .iter()
        .map(|code| {
            let said = words.warning(code);
            let why = words.warning_why(code).is_some();
            let mark = if why {
                look::SPACE[1] + explain::glyph(size::TEXT)
            } else {
                0.0
            };
            let driving = driver_install::offered_for(code);
            let (text, install) = if driving {
                let natural = DriverInstall::natural_width(
                    painter,
                    code,
                    Place::Overview,
                    palette,
                    words,
                    &band.installing,
                );
                let row = driver_install::row(width, DOT, DOT_GAP, SAID_LEAST, natural);
                let install = DriverInstall::new(
                    painter,
                    code,
                    Place::Overview,
                    row.column,
                    palette,
                    words,
                    &band.installing,
                );
                (row.said, Some((install, row)))
            } else {
                (width - DOT - DOT_GAP, None)
            };
            let lines = wrapped(
                painter,
                &said,
                Face::Body,
                size::TEXT,
                palette.ink_dim,
                text - mark,
                0.0,
            );
            let versions = (code == "driver_outdated")
                .then_some(band.versions.as_deref())
                .flatten()
                .map(|versions| {
                    Text::new(
                        painter,
                        versions,
                        Face::Body,
                        size::SMALL,
                        0.0,
                        palette.ink_faint,
                    )
                });
            WarningRow {
                lines,
                versions,
                why,
                install,
            }
        })
        .collect()
}

fn warnings_height(
    painter: &Painter,
    width: f32,
    band: &Band,
    palette: &Palette,
    words: &dyn Words,
) -> f32 {
    let warnings = warning_lines(painter, width, band, palette, words);
    if warnings.is_empty() {
        return 0.0;
    }
    let rows: f32 = warnings.iter().map(WarningRow::height).sum();
    #[expect(clippy::cast_precision_loss, reason = "a few warnings")]
    let gaps = look::SPACE[2] * (warnings.len() - 1) as f32;
    rows + gaps
}

/// The profile's metric: the switch, or the name where there is no choice;
/// and the switch to the BIOS under it.
fn choice_width(painter: &Painter, band: &Band, palette: &Palette, words: &dyn Words) -> f32 {
    let name = caps(painter, words.profile(), palette).width();
    let field = if band.profiles.len() > 1 {
        profile_switch::width(
            painter,
            &band.profiles,
            band.connected,
            band.can_operate,
            palette,
        )
    } else {
        metric::width(painter, &profile_metric(band, words), palette)
    };
    let handing = if band.offers_handing() {
        handing_width(painter, band, palette, words)
    } else {
        0.0
    };
    name.max(field).max(handing)
}

fn profile_metric<'a>(band: &'a Band, words: &'a dyn Words) -> Metric<'a> {
    Metric {
        name: words.profile(),
        value: band
            .profile
            .as_deref()
            .unwrap_or(crate::words::shared::MISSING),
        note: None,
        quality: None,
    }
}

fn cycle_metric<'a>(band: &'a Band, words: &'a dyn Words) -> Option<Metric<'a>> {
    band.cycle.as_ref().map(|(every, cycles)| Metric {
        name: words.cycle(),
        value: every,
        note: Some(cycles),
        quality: None,
    })
}

/// The button to the BIOS or back, and the mark beside it where the right
/// is missing.
fn handing_button(painter: &Painter, band: &Band, palette: &Palette, words: &dyn Words) -> Minor {
    if band.released() {
        Minor::new(painter, words.resume_all(), palette)
    } else {
        // As the control page's danger button: an edge in the colour of "look
        // here", and the word in it.
        Minor::new(painter, words.release_all(), palette)
            .edged(mix_oklab(palette.warn, 0.55, palette.line))
            .inked(palette.warn)
    }
}

fn handing_width(painter: &Painter, band: &Band, palette: &Palette, words: &dyn Words) -> f32 {
    let mark = if band.connected && !band.can_operate {
        look::SPACE[2] + explain::glyph(size::BODY)
    } else {
        0.0
    };
    handing_button(painter, band, palette, words).width() + mark
}

/// How narrow the running part's content can stand: the profile's choice
/// with the cycle under it, each as wide as it says (`cycle_under`).
fn running_least(painter: &Painter, band: &Band, palette: &Palette, words: &dyn Words) -> f32 {
    let cycle =
        cycle_metric(band, words).map_or(0.0, |metric| metric::width(painter, &metric, palette));
    choice_width(painter, band, palette, words).max(cycle)
}

/// How wide the running part's metrics are on one row.
fn running_width(painter: &Painter, band: &Band, palette: &Palette, words: &dyn Words) -> f32 {
    let choice = choice_width(painter, band, palette, words);
    let cycle = cycle_metric(band, words).map_or(0.0, |metric| {
        METRICS_GAP + metric::width(painter, &metric, palette)
    });
    choice + cycle
}

fn choice_height(
    painter: &Painter,
    band: &Band,
    palette: &Palette,
    words: &dyn Words,
    now: u64,
) -> f32 {
    let field = if band.profiles.len() > 1 {
        line_height(size::SMALL) + CHOICE_GAP + profile_switch::HEIGHT
    } else {
        metric::height(painter, &profile_metric(band, words), now, palette, words)
    };
    let handing = if band.offers_handing() {
        CHOICE_GAP + look::SPACE[1] + Minor::height()
    } else {
        0.0
    };
    field + handing
}

/// Whether the cycle goes under the profile's choice in a part `inner`
/// wide: the metrics wrap, each as wide as what it
/// says, the second under the first where the two do not fit beside one
/// another.
fn cycle_under(
    painter: &Painter,
    inner: f32,
    band: &Band,
    palette: &Palette,
    words: &dyn Words,
) -> bool {
    running_width(painter, band, palette, words) > inner + 0.01
}

fn running_height(
    painter: &Painter,
    inner: f32,
    band: &Band,
    palette: &Palette,
    words: &dyn Words,
) -> f32 {
    let choice = choice_height(painter, band, palette, words, 0);
    let cycle = cycle_metric(band, words).map_or(0.0, |metric| {
        metric::height(painter, &metric, 0, palette, words)
    });
    if cycle > 0.0 && cycle_under(painter, inner, band, palette, words) {
        choice + METRICS_ROW_GAP + cycle
    } else {
        choice.max(cycle)
    }
}

/// The board's grid at a width: columns, each tile's width, rows.
fn board_grid(width: f32, count: usize) -> (usize, f32, usize) {
    let inner = width - 2.0 * BOARD_SIDE;
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "a handful of columns"
    )]
    let columns = (((inner + TILE_GAP) / (TILE_LEAST + TILE_GAP)).floor() as usize).max(1);
    #[expect(clippy::cast_precision_loss, reason = "a handful of columns")]
    let each = (inner - TILE_GAP * (columns - 1) as f32) / columns as f32;
    (columns, each, count.div_ceil(columns))
}

/// A tile's height: its label's line and its reading's.
fn tile_height() -> f32 {
    let small = line_height(size::SMALL);
    let label = GLYPH.max(baseline_in(Face::Semibold, size::SMALL, small))
        + (small - baseline_in(Face::Semibold, size::SMALL, small));
    label + 1.0 + line_height(size::HEAD)
}

fn board_height(
    _painter: &Painter,
    width: f32,
    band: &Band,
    _palette: &Palette,
    _words: &dyn Words,
) -> f32 {
    let tiles = band
        .board
        .chosen
        .iter()
        .filter(|id| band.board.values.iter().any(|value| &value.id == *id))
        .count();
    if tiles == 0 {
        return 0.0;
    }
    let (_, _, rows) = board_grid(width, tiles);
    #[expect(clippy::cast_precision_loss, reason = "a few rows")]
    let rows_f = rows as f32;
    1.0 + BOARD_TOP + tile_height() * rows_f + TILE_ROW_GAP * (rows_f - 1.0) + BOARD_BOTTOM
}

/// Draws the band in `rect`.
#[expect(
    clippy::too_many_lines,
    reason = "the band's parts in the document's order"
)]
pub(super) fn show(ui: &Ui, rect: Rect, band: &Band, cx: &mut Cx<'_>, overview: &mut Overview) {
    let speech = cx.state.speech;
    let words: &dyn Words = &*speech;
    let palette = cx.palette;
    let painter = ui.painter().clone();
    let laid = lay(&painter, rect.width(), band, &palette, words, cx.now);
    let inner = panel(
        ui,
        Rect::from_min_size(rect.min, vec2(rect.width(), laid.height)),
        &palette,
    );
    let id = Id::NULL.with("overview-band");
    let kept = &mut overview.band;

    // The head, and the emergency's tag, the trust marking and the button
    // where it put them.
    let head = head_of(&painter, band, &palette, words);
    let placed = head::show(ui, id.with("head"), inner, &head, &palette, cx.state);
    let mut badges = placed.badges.iter();
    if band.status.as_ref().is_some_and(|status| status.emergency)
        && let Some(at) = badges.next()
    {
        let tag = emergency_tag(&painter, &palette, words);
        let glyph = explain::glyph(size::BODY);
        let height = tag.height().max(glyph);
        let tag_at = pos2(at.x, at.y + (height - tag.height()) / 2.0);
        tag.show(ui, id.with("emergency"), tag_at, None, &palette, cx.state);
        explain::show(
            ui,
            id.with("emergency-why"),
            pos2(
                at.x + tag.width() + look::SPACE[1],
                at.y + (height - glyph) / 2.0,
            ),
            size::BODY,
            &explain::Says::about(words, &band.emergency_why, words.emergency()),
            &palette,
            &mut cx.state.focus,
        );
    }
    if !band.board.values.is_empty()
        && let Some(tag) = trust_tag(&painter, band, &palette, words)
        && let Some(at) = badges.next()
    {
        tag.show(ui, id.with("trust"), *at, &palette, cx.state);
    }
    if let Some(at) = placed.actions.first() {
        let button = Minor::new(&painter, words.board_choose(), &palette);
        if button.show(ui, id.with("choose"), *at, true, &palette, cx.state) {
            kept.choosing = true;
        }
    }

    // The parts.
    let top = inner.min.y + laid.head;
    let parts_rect = Rect::from_min_size(
        pos2(inner.min.x, top),
        vec2(inner.width(), laid.parts_height),
    );
    if laid.row {
        painter.rect_filled(
            snapped(ui, parts_rect),
            CornerRadius::ZERO,
            palette.line_soft,
        );
    }
    #[cfg(test)]
    #[cfg(feature = "mock")]
    super::noted::with(|noted| {
        noted.band = Some(super::noted::Band {
            rect: Rect::from_min_size(rect.min, vec2(rect.width(), laid.height)),
            head: Rect::from_min_size(inner.min, vec2(inner.width(), laid.head)),
            parts: laid
                .parts
                .iter()
                .map(|(part, place)| (part.name(), place.translate(parts_rect.min.to_vec2())))
                .collect(),
        });
    });
    for (at, (part, place)) in laid.parts.iter().enumerate() {
        let place = place.translate(parts_rect.min.to_vec2());
        let after_warmest = at == 0 || laid.parts.get(at - 1).is_some_and(|(each, _)| each.big());
        if laid.row {
            painter.rect_filled(snapped(ui, place), CornerRadius::ZERO, palette.bg_panel);
        }
        let content_top = match part {
            _ if part.big() => place.min.y,
            _ if laid.row || after_warmest => place.min.y + PART_TOP,
            _ => place.min.y + PART_TOP_STACKED,
        };
        let side = if part.big() { 0.0 } else { PART_SIDE };
        let content = Rect::from_min_max(
            pos2(place.min.x + side, content_top),
            pos2(place.max.x - side, place.max.y),
        );
        match part {
            Part::Warmest => {
                if let Some(warmest) = &band.warmest {
                    hero::show(
                        ui,
                        id.with("warmest"),
                        content,
                        &warmest_hero(band, warmest, words),
                        cx.now,
                        &palette,
                        words,
                        cx.state,
                    );
                }
            }
            Part::Battery => battery::show(
                ui,
                id.with("battery"),
                content,
                laid.battery,
                &band.batteries,
                cx.now,
                &palette,
                words,
                cx.state,
            ),
            Part::Alarms => show_alarms(ui, id, content, band, &palette, words, cx.state),
            Part::Loop => show_loop(ui, id, content, band, &laid, &palette, words, cx),
            Part::Running => show_running(ui, id, content, band, kept, &palette, words, cx),
        }
        // A big reading has a line under it where the parts stand under one
        // another: the warmest reading's, and the battery's under it
        // (ADR-0276).
        if part.big() && !laid.row {
            let rule = Rect::from_min_size(
                pos2(place.min.x, place.max.y - 1.0),
                vec2(place.width(), 1.0),
            );
            painter.rect_filled(snapped(ui, rule), CornerRadius::ZERO, palette.line_soft);
        }
    }

    // The board's values, chosen.
    if laid.board > 0.0 {
        let board = Rect::from_min_size(
            pos2(inner.min.x, parts_rect.max.y),
            vec2(inner.width(), laid.board),
        );
        show_board(ui, board, band, &palette, words);
    }

    if kept.choosing {
        let locked = band.locked(words);
        let open = board_choice::show(
            ui,
            id.with("choice"),
            &mut kept.choice,
            &band.board,
            locked,
            &palette,
            cx,
        );
        if !open {
            kept.choosing = false;
        }
    }
}

/// The alarms' part.
fn show_alarms(
    ui: &Ui,
    id: Id,
    content: Rect,
    band: &Band,
    palette: &Palette,
    words: &dyn Words,
    state: &mut State,
) {
    let painter = ui.painter();
    let line = line_height(size::TEXT);
    let mut y = content.min.y;
    for (waits, said) in alarm_lines(band, words) {
        let text = Text::new(painter, &said, Face::Semibold, size::TEXT, 0.0, palette.ink);
        let baseline = y + text.baseline_in(line);
        // The mark: a ring for what nobody has acknowledged - in the colour
        // of alarm where a high one is among them, in amber where not, as
        // the light has it -, a dot in amber for what holds; 9 px, a pixel
        // up.
        let mark = Rect::from_min_size(pos2(content.min.x, baseline - 10.0), vec2(9.0, 9.0));
        if waits {
            let ring = if band.waiting_high > 0 {
                palette.bad
            } else {
                palette.warn
            };
            painter.circle_stroke(mark.center(), 3.5, Stroke::new(2.0, ring));
        } else {
            painter.circle_filled(mark.center(), 4.5, palette.warn);
        }
        text.paint_on_baseline(painter, content.min.x + 9.0 + look::SPACE[3], baseline);
        y += line + look::SPACE[1];
    }
    let (_, (lines, button_at)) = where_lay(painter, content.width(), palette, words);
    let note = line_height(size::NOTE);
    let top = y;
    let single = lines.len() == 1 && button_at.y < note;
    for (at, text) in lines.iter().enumerate() {
        #[expect(clippy::cast_precision_loss, reason = "a few lines")]
        let line_top = top + note * at as f32 + if single { button_at.y } else { 0.0 };
        text.paint_in_line(painter, pos2(content.min.x, line_top), note);
    }
    let button = Minor::new(painter, words.open_events(), palette);
    let at = if single {
        pos2(content.min.x + button_at.x, top)
    } else {
        pos2(content.min.x + button_at.x, top + button_at.y)
    };
    if button.show(ui, id.with("events"), at, true, palette, state) && state.go(Page::Events) {
        state.focus.land(ui, Landing::Title);
    }
}

/// The loop's part: the outputs' cards, or the sentence; the warnings.
#[expect(
    clippy::too_many_arguments,
    reason = "the part, what it says and the page's state"
)]
#[expect(
    clippy::too_many_lines,
    reason = "the cards or the sentence, then each warning with its dot, its mark and the driver's button"
)]
fn show_loop(
    ui: &Ui,
    id: Id,
    content: Rect,
    band: &Band,
    laid: &Laid,
    palette: &Palette,
    words: &dyn Words,
    cx: &mut Cx<'_>,
) {
    let painter = ui.painter();
    let mut y = content.min.y;
    if band.sentence {
        // "REGELUNG" and what the loop is doing: on one line where both fit,
        // the sentence under the name where they do not.
        let sentence = loop_sentence(painter, content.width(), band, palette, words);
        let line = line_height(size::BODY);
        if sentence.under {
            let small = line_height(size::SMALL);
            sentence
                .name
                .paint_in_line(painter, pos2(content.min.x, y), small);
            let mut top = y + small + look::SPACE[0];
            for doing in &sentence.doing {
                doing.paint_in_line(painter, pos2(content.min.x, top), line);
                top += line;
            }
        } else if let Some(doing) = sentence.doing.first() {
            let baseline = y + doing.baseline_in(line);
            sentence
                .name
                .paint_on_baseline(painter, content.min.x, baseline);
            doing.paint_on_baseline(
                painter,
                content.min.x + sentence.name.width() + look::SPACE[3],
                baseline,
            );
        }
        y += sentence.height;
    }
    if let Some((columns, each, rows)) = &laid.outputs {
        if band.sentence {
            y += PART_GAP;
        }
        let acknowledgeable = band.acknowledgeable(cx.state);
        // The cards are a list named by what they are
        // (`regulation_outputs`): those in trouble first, then those held
        // (ADR-0241).
        #[expect(clippy::cast_precision_loss, reason = "a few rows")]
        let tall = rows.iter().sum::<f32>() + OUTPUT_GAP * rows.len().saturating_sub(1) as f32;
        Told::new(egui::Role::List)
            .named(words.regulation_outputs())
            .container()
            .keeps_texts()
            .at(
                ui,
                id.with("outputs"),
                Rect::from_min_size(pos2(content.min.x, y), vec2(content.width(), tall)),
            );
        for (row, (cards, height)) in band.cards.chunks(*columns).zip(rows).enumerate() {
            for (at, card) in cards.iter().enumerate() {
                #[expect(clippy::cast_precision_loss, reason = "a handful of columns")]
                let x = content.min.x + at as f32 * (each + OUTPUT_GAP);
                let rect = Rect::from_min_size(pos2(x, y), vec2(*each, *height));
                let card_id = id.with(("output", row, at));
                match &card.shown {
                    Shown::Held(output) => show_card(
                        ui,
                        card_id,
                        rect,
                        output,
                        &card.alarms,
                        acknowledgeable,
                        palette,
                        words,
                        cx,
                    ),
                    Shown::Trouble(troubled) => trouble_card::show(
                        ui,
                        card_id,
                        rect,
                        troubled,
                        &card.alarms,
                        acknowledgeable,
                        palette,
                        words,
                        cx,
                    ),
                }
            }
            y += height + OUTPUT_GAP;
        }
        y -= OUTPUT_GAP;
    }
    let warnings = warning_lines(painter, content.width(), band, palette, words);
    if warnings.is_empty() {
        return;
    }
    y += PART_GAP;
    let line = line_height(size::TEXT);
    for (warning, code) in warnings.iter().zip(&band.warnings) {
        let row_top = y;
        let height = warning.height();
        y = row_top + warning.said_drop();
        let lines = &warning.lines;
        let first = lines.first().map_or(line, |text| text.baseline_in(line));
        // The dot, 7 px in amber, a pixel above the first line's middle.
        let dot = Rect::from_min_size(pos2(content.min.x, y + first - 8.0), vec2(DOT, DOT));
        painter.circle_filled(dot.center(), DOT / 2.0, palette.warn);
        let left = content.min.x + DOT + DOT_GAP;
        for (at, text) in lines.iter().enumerate() {
            #[expect(clippy::cast_precision_loss, reason = "a few lines")]
            let top = y + line * at as f32;
            text.paint_in_line(painter, pos2(left, top), line);
        }
        if warning.why
            && let Some(last) = lines.last()
            && let Some(says) = words.warning_why(code)
        {
            #[expect(clippy::cast_precision_loss, reason = "a few lines")]
            let top = y + line * (lines.len() - 1) as f32;
            let glyph = explain::glyph(size::TEXT);
            explain::show(
                ui,
                id.with(("warning", code.as_str())),
                pos2(
                    left + last.width() + look::SPACE[1],
                    top + (line - glyph) / 2.0,
                ),
                size::TEXT,
                &explain::Says::plain(words, says),
                palette,
                &mut cx.state.focus,
            );
        }
        #[expect(clippy::cast_precision_loss, reason = "a few lines")]
        let said = line * lines.len() as f32;
        y += said + if warning.why { MARK_EXTRA } else { 0.0 };
        if let Some(versions) = &warning.versions {
            y += look::SPACE[0];
            versions.paint_in_line(painter, pos2(left, y), line_height(size::SMALL));
        }
        if let Some((install, row)) = &warning.install {
            let top = if row.under {
                row_top + warning.said_height() + look::SPACE[2]
            } else {
                row_top
            };
            install.show(
                ui,
                id.with(("install", code.as_str())),
                pos2(content.max.x - row.column, top),
                row.column,
                Place::Overview,
                palette,
                cx.state,
            );
        }
        y = row_top + height + look::SPACE[2];
    }
}

/// "REGELUNG" and what the loop is doing, laid out in a width: a line that
/// wraps, 2 px between rows and 8 px beside, so that
/// the sentence goes under the name where both do not fit beside each other
/// - and wraps itself there, no wider than its line.
struct LoopSentence {
    name: Text,
    doing: Vec<Text>,
    /// The sentence under the name.
    under: bool,
    height: f32,
}

/// The loop's sentence at `width`.
fn loop_sentence(
    painter: &Painter,
    width: f32,
    band: &Band,
    palette: &Palette,
    words: &dyn Words,
) -> LoopSentence {
    let name = caps(painter, words.regulation(), palette);
    let regulating = band.status.as_ref().is_some_and(|status| status.regulating);
    // Regulating is the one state of the loop worth a colour.
    let colour = if regulating {
        palette.good
    } else {
        palette.ink_dim
    };
    let line = line_height(size::BODY);
    let one = Text::new(painter, &band.doing, Face::Body, size::BODY, 0.0, colour);
    if name.width() + look::SPACE[3] + one.width() <= width + 0.01 {
        return LoopSentence {
            name,
            doing: vec![one],
            under: false,
            height: line,
        };
    }
    let doing = wrapped(
        painter,
        &band.doing,
        Face::Body,
        size::BODY,
        colour,
        width,
        0.0,
    );
    #[expect(clippy::cast_precision_loss, reason = "a few lines")]
    let height = line_height(size::SMALL) + look::SPACE[0] + line * doing.len() as f32;
    LoopSentence {
        name,
        doing,
        under: true,
        height,
    }
}

/// A card's ground and edge: `bg_row_hot` under the pointer, the edge in
/// `colour`, and the focus ring over it where the keyboard is on the card.
fn edge(
    ui: &Ui,
    painter: &Painter,
    rect: Rect,
    hovered: bool,
    ringed: bool,
    colour: egui::Color32,
    palette: &Palette,
) {
    let boxed = snapped(ui, rect);
    if hovered {
        painter.rect_filled(boxed, CornerRadius::same(4), palette.bg_row_hot);
    }
    painter.rect_stroke(
        boxed,
        CornerRadius::same(4),
        Stroke::new(1.0, colour),
        StrokeKind::Inside,
    );
    if ringed {
        painter.rect_stroke(
            boxed.shrink(0.0),
            CornerRadius::same(4),
            Stroke::new(2.0, palette.focus()),
            StrokeKind::Inside,
        );
    }
}

/// Leads to the control page with this output's row opened (ADR-0165;
/// `open` in the page's address, ADR-0163): a held output's card
/// and one in trouble alike.
fn open_row(ui: &Ui, control: &str, cx: &mut Cx<'_>) {
    cx.state.keep(Page::Control, &[("open", control)]);
    if cx.state.go(Page::Control) {
        cx.state.focus.land(ui, Landing::Title);
    }
}

/// A card's name and the role's tag after it, on the head line from
/// `left`, `top`: says where the tag ends and the line's baseline. The
/// name is the card's button's, inside it, so it is read once, as the
/// button's.
fn name_and_role(
    painter: &Painter,
    left: f32,
    top: f32,
    name: &str,
    role: Option<&str>,
    palette: &Palette,
    words: &dyn Words,
) -> (f32, f32) {
    let small = line_height(size::TEXT);
    let name = Text::new(painter, name, Face::Semibold, size::TEXT, 0.0, palette.ink);
    let baseline = top + name.baseline_in(small);
    name.paint_on_baseline(painter, left, baseline);
    crate::shell::access::hidden_on(
        painter,
        Rect::from_min_size(pos2(left, top), vec2(name.width(), small)),
    );
    let mut x = left + name.width();
    if let Some(role) = role {
        let tag = Tag::new(painter, words.role_name(role), palette.accent, palette.line);
        x += WHO_GAP;
        tag.paint(painter, pos2(x, baseline - tag.baseline()));
        x += tag.width();
    }
    (x, baseline)
}

/// The dot that parts what follows on a card's head line from the tag, in
/// the room before it at `x`: for the eye alone.
fn dot_after(painter: &Painter, x: f32, baseline: f32, palette: &Palette) {
    let note = line_height(size::NOTE);
    let dot = Text::new(painter, "·", Face::Body, size::NOTE, 0.0, palette.ink_faint);
    dot.paint_on_baseline(painter, x + WHO_GAP, baseline);
    crate::shell::access::hidden_on(
        painter,
        Rect::from_min_max(
            pos2(x + WHO_GAP, baseline - note),
            pos2(x + WHO_GAP + dot.width(), baseline + note / 2.0),
        ),
    );
}

/// One output's card: the head line, the alarms that name the output where
/// there are any (ADR-0241), the bow with its duty, the speed and the
/// source, and its last hour where the card is wide.
#[expect(
    clippy::too_many_lines,
    reason = "the card's parts in the document's order"
)]
#[expect(
    clippy::too_many_arguments,
    reason = "the card, its output and alarms, and the page's state"
)]
fn show_card(
    ui: &Ui,
    id: Id,
    rect: Rect,
    output: &HeldOutput,
    alarms: &[Alarm],
    acknowledgeable: bool,
    palette: &Palette,
    words: &dyn Words,
    cx: &mut Cx<'_>,
) {
    let painter = ui.painter().clone();
    // The card is an item of the outputs' list: what it shows is read
    // inside it, in the order it is drawn.
    crate::shell::access::item(ui, id.with("item"), rect);
    // The whole card leads to the control page with its row opened
    // (ADR-0165): its name is the button and reaches over it.
    let response = ui
        .interact(rect, id, Sense::click())
        .on_hover_cursor(CursorIcon::PointingHand);
    let focused = cx.state.focus.stop(ui, &response, Ring::inset(rect, 0.0));
    // The button, named "„CPU-Lüfter“ … öffnen", holds the name alone: the
    // role, what the output is doing with the curve's link, and the figures
    // stand beside it in the item, and no control inside another. Its texts
    // are not covered by it.
    Told::button(&words.output_opens(&output.name))
        .keeps_texts()
        .on(ui, &response);

    // Its edge in the colour of the most urgent alarm that holds for its
    // output (ADR-0241), the line's otherwise.
    edge(
        ui,
        &painter,
        rect,
        response.hovered(),
        cx.state.focus.visible(focused),
        trouble_card::edge_of(alarms, palette).unwrap_or(palette.line),
        palette,
    );
    if crate::shell::focus::activated(ui, &response, false) {
        open_row(ui, &output.control.id, cx);
    }

    let left = rect.min.x + 1.0 + CARD_SIDE;
    let inner = rect.width() - 2.0 * (1.0 + CARD_SIDE);
    let right = left + inner;
    let top = rect.min.y + 1.0 + CARD_TOP;

    // The head line: the name, the role's tag, and what it is doing.
    let (x, baseline) = name_and_role(
        &painter,
        left,
        top,
        &output.name,
        output.role.as_deref(),
        palette,
        words,
    );
    let wraps = who_wraps(&painter, inner, output, palette, words);
    let note = line_height(size::NOTE);
    let (doing_x, doing_baseline) = if wraps {
        (
            left,
            top + look::TARGET + baseline_in(Face::Body, size::NOTE, note),
        )
    } else {
        (x + SEP + WHO_GAP, baseline)
    };
    let doing_room = right - doing_x;
    if !wraps && (output.curve.is_some() || output.doing.is_some()) {
        dot_after(&painter, x, baseline, palette);
    }
    if let Some((_, curve)) = &output.curve {
        let lead = Text::new(
            &painter,
            words.follows_curve(),
            Face::Body,
            size::NOTE,
            0.0,
            palette.ink_faint,
        );
        lead.paint_on_baseline(&painter, doing_x, doing_baseline);
        let link_x = doing_x + lead.width() + look::SPACE[1];
        let link = Clipped::new(
            &painter,
            curve,
            Face::Body,
            size::NOTE,
            0.0,
            palette.link(palette.accent),
            (right - link_x).max(0.0),
        );
        // A link to that curve on "Profile & Kurven" (ADR-0193,
        // decided on 2026-10-22), over the card's surface: drawn after the
        // card's own button, so the press is the link's.
        let (drawn, followed) = link.show_link(
            ui,
            id.with("curve"),
            link_x,
            doing_baseline,
            note,
            palette,
            cx.state,
        );
        if followed && let Some((curve, _)) = &output.curve {
            cx.state.curve_editor.show_in(curve);
            if cx.state.go(Page::Curves) {
                cx.state.focus.land(ui, Landing::Title);
            }
        }
        let underline = Rect::from_min_size(
            pos2(drawn.min.x, doing_baseline.round() + 1.0),
            vec2(drawn.width(), 1.0),
        );
        painter.rect_filled(
            snapped(ui, underline),
            CornerRadius::ZERO,
            palette.link(palette.accent),
        );
    } else if let Some(doing) = &output.doing {
        let text = Clipped::new(
            &painter,
            doing,
            Face::Body,
            size::NOTE,
            0.0,
            palette.ink_faint,
            doing_room.max(0.0),
        );
        text.show(
            ui,
            id.with("doing"),
            doing_x,
            doing_baseline,
            note,
            palette,
            cx.state,
        );
    }

    // The alarms that name the output, under the head line, so that the
    // figures keep the foot of the cards beside it (ADR-0241).
    let marked = trouble_card::marked_of(&painter, inner, alarms, palette, words);
    if !marked.is_empty() {
        let head = if wraps {
            look::TARGET + note
        } else {
            look::TARGET
        };
        trouble_card::show_marked(
            ui,
            id.with("alarms"),
            pos2(left, top + head + CARD_GAP),
            &marked,
            acknowledgeable,
            palette,
            words,
            cx,
        );
    }

    // The body, at the card's foot: the bow, the readings, the hour.
    let wide = inner >= PAST_FROM && output.spark.is_some();
    let row_one = readings_height(output).max(arc::SIZE / 2.0);
    let body_bottom = rect.max.y - 1.0 - CARD_BOTTOM;
    let row_bottom = if wide {
        body_bottom - BODY_ROW_GAP - times_line()
    } else {
        body_bottom
    };
    let row_top = row_bottom - row_one;
    let arc_at = pos2(left, row_bottom - arc::SIZE / 2.0);
    arc::paint(&painter, arc_at, arc::SIZE, output.duty, palette);
    // Each figure named for a screen reader before it (`control_duty`, and
    // the speed's and the source's likewise): a figure alone does not say what it counts.
    let line = figure_line();
    said_before(
        ui,
        id.with("duty-said"),
        Rect::from_min_size(
            pos2(left, row_bottom - line_height(size::HEAD)),
            vec2(arc::SIZE, line_height(size::HEAD)),
        ),
        words.control_duty(),
    );
    figure(
        &painter,
        output.duty,
        "load",
        size::HEAD,
        pos2(left + arc::SIZE / 2.0, row_bottom - 2.0),
        true,
        palette,
        words,
    );
    let readings_x = left + arc::SIZE + BODY_GAP;
    let readings_width = if wide {
        FIGURES_WIDE
    } else {
        right - readings_x
    };
    let readings_top = row_bottom - readings_height(output);
    let mono_baseline = baseline_in(Face::Mono, size::TEXT, line);
    said_before(
        ui,
        id.with("speed-said"),
        Rect::from_min_size(pos2(readings_x, readings_top), vec2(readings_width, line)),
        words.control_speed(),
    );
    figure(
        &painter,
        output.speed,
        "speed",
        size::TEXT,
        pos2(readings_x, readings_top + mono_baseline),
        false,
        palette,
        words,
    );
    if let Some(source_note) = &output.source.note {
        let source_top = readings_top + line + 1.0;
        let celsius = output
            .source
            .celsius
            .or_else(|| last_of(output.source.quality.as_ref()));
        said_before(
            ui,
            id.with("source-said"),
            Rect::from_min_size(pos2(readings_x, source_top), vec2(readings_width, line)),
            words.control_source(),
        );
        let end = figure(
            &painter,
            celsius,
            "temperature",
            size::TEXT,
            pos2(readings_x, source_top + mono_baseline),
            false,
            palette,
            words,
        );
        if let Some(mark) = ValueMark::new(
            &painter,
            output.source.celsius,
            output.source.quality.as_ref(),
            false,
            cx.now,
            true,
            palette,
            words,
        ) {
            mark.show(
                ui,
                id.with("mark"),
                pos2(
                    end + look::SPACE[1],
                    source_top + mono_baseline - mark.baseline(),
                ),
                palette,
                cx.state,
            );
        }
        let note_top = source_top + line + 1.0;
        let text = Clipped::new(
            &painter,
            source_note,
            Face::Body,
            size::NOTE,
            0.0,
            palette.ink_faint,
            readings_width,
        );
        text.show(
            ui,
            id.with("note"),
            readings_x,
            note_top + text.text.baseline_in(note),
            note,
            palette,
            cx.state,
        );
    }
    if wide && let Some(spark) = &output.spark {
        let past = Rect::from_min_max(
            pos2(readings_x + FIGURES_WIDE + BODY_GAP, row_top),
            pos2(right, body_bottom),
        );
        output::paint_bands(&painter, past, row_one, spark, palette, words);
    }
}

/// What a figure of the card counts, said to a screen reader alone before
/// the figure: a label of its own in `rect`, where the figure
/// is drawn, that hides nothing drawn there.
fn said_before(ui: &Ui, id: Id, rect: Rect, words: &str) {
    Told::new(egui::Role::Label)
        .named(words)
        .keeps_texts()
        .at(ui, id, rect);
}

/// A figure with its unit smaller beside it; a dash without a unit where
/// there is none. `centred` puts it in the middle of `at`
/// rather than from it. Says where it ends.
#[expect(
    clippy::too_many_arguments,
    reason = "the figure, its size and its place"
)]
fn figure(
    painter: &Painter,
    value: Option<f64>,
    kind: &str,
    type_size: f32,
    at: Pos2,
    centred: bool,
    palette: &Palette,
    words: &dyn Words,
) -> f32 {
    let ink = if value.is_some() {
        palette.ink
    } else {
        palette.ink_faint
    };
    let number = Text::new(
        painter,
        &words.reading(value, kind),
        Face::Mono,
        type_size,
        0.0,
        ink,
    );
    let unit = value.map(|value| {
        Text::new(
            painter,
            &words.unit(kind, Some(value)),
            Face::Body,
            size::SMALL,
            0.0,
            palette.ink_faint,
        )
    });
    let width = number.width()
        + unit
            .as_ref()
            .map_or(0.0, |unit| look::SPACE[0] + unit.width());
    let x = if centred { at.x - width / 2.0 } else { at.x };
    number.paint_on_baseline(painter, x, at.y);
    if let Some(unit) = &unit {
        unit.paint_on_baseline(painter, x + number.width() + look::SPACE[0], at.y);
    }
    x + width
}

/// Why the switch to the BIOS and back cannot be pressed without the right
/// to operate, and the button the mark stands beside, which it is named
/// after (`resume_all`, `release_all`).
fn handing_why<'a>(band: &Band, words: &'a dyn Words) -> (&'a str, &'a str) {
    if band.released() {
        (words.needs_operate_resume(), words.resume_all())
    } else {
        (words.needs_operate_release(), words.release_all())
    }
}

/// The running part: the profile, the switch to the BIOS, the cycle.
#[expect(
    clippy::too_many_arguments,
    reason = "the part, what it says and the page's state"
)]
fn show_running(
    ui: &Ui,
    id: Id,
    content: Rect,
    band: &Band,
    kept: &mut Kept,
    palette: &Palette,
    words: &dyn Words,
    cx: &mut Cx<'_>,
) {
    let painter = ui.painter().clone();
    let small = line_height(size::SMALL);
    let mut y = content.min.y;
    let left = content.min.x;
    let choice = choice_width(&painter, band, palette, words);
    if band.profiles.len() > 1 {
        caps(&painter, words.profile(), palette).paint_in_line(&painter, pos2(left, y), small);
        y += small + CHOICE_GAP;
        profile_switch::show(
            ui,
            id.with("switch"),
            pos2(left, y),
            &mut kept.switch,
            &band.profiles,
            band.active.as_deref(),
            band.connected,
            band.can_operate,
            palette,
            cx.state,
        );
        y += profile_switch::HEIGHT;
    } else {
        let metric = profile_metric(band, words);
        y += metric::show(
            ui,
            id.with("profile"),
            Rect::from_min_size(pos2(left, y), vec2(choice, 100.0)),
            &metric,
            cx.now,
            palette,
            words,
            cx.state,
        );
    }
    if band.offers_handing() {
        y += CHOICE_GAP + look::SPACE[1];
        let button = handing_button(&painter, band, palette, words);
        // Not while either direction is on its way (`handable`).
        let handable = band.connected && band.can_operate && !cx.state.handover.busy;
        // Neither direction asks first (`handover.release`,
        // `handover.resume`, ADR-0244).
        let pressed = button.show(
            ui,
            id.with("handing"),
            pos2(left, y),
            handable,
            palette,
            cx.state,
        );
        if pressed && handable {
            if band.released() {
                cx.state.handover.resume(&mut cx.state.requests);
            } else {
                cx.state.handover.release(&mut cx.state.requests);
            }
        }
        if band.connected && !band.can_operate {
            let glyph = explain::glyph(size::BODY);
            let (says, topic) = handing_why(band, words);
            explain::show(
                ui,
                id.with("handing-why"),
                pos2(
                    left + button.width() + look::SPACE[2],
                    y + (Minor::height() - glyph) / 2.0,
                ),
                size::BODY,
                &explain::Says::about(words, says, topic),
                palette,
                &mut cx.state.focus,
            );
        }
    }
    if let Some(metric) = cycle_metric(band, words) {
        let under = cycle_under(&painter, content.width(), band, palette, words);
        let at = if under {
            pos2(
                left,
                content.min.y
                    + choice_height(&painter, band, palette, words, cx.now)
                    + METRICS_ROW_GAP,
            )
        } else {
            pos2(left + choice + METRICS_GAP, content.min.y)
        };
        let width = metric::width(&painter, &metric, palette);
        metric::show(
            ui,
            id.with("cycle"),
            Rect::from_min_size(at, vec2(width, 100.0)),
            &metric,
            cx.now,
            palette,
            words,
            cx.state,
        );
    }
}

/// The board's values chosen, a tile each.
fn show_board(ui: &Ui, rect: Rect, band: &Band, palette: &Palette, words: &dyn Words) {
    let painter = ui.painter();
    let rule = Rect::from_min_size(rect.min, vec2(rect.width(), 1.0));
    painter.rect_filled(snapped(ui, rule), CornerRadius::ZERO, palette.line_soft);
    let tiles: Vec<&BoardValue> = board::tiles_of(&band.board.values, &band.board.chosen);
    let (columns, each, _) = board_grid(rect.width(), tiles.len());
    // The tiles are a list named by what they are (`board_values`).
    Told::new(egui::Role::List)
        .named(words.board_values())
        .container()
        .keeps_texts()
        .at(ui, Id::NULL.with("hwcockpit board values"), rect);
    let small = line_height(size::SMALL);
    let label_baseline = GLYPH.max(baseline_in(Face::Semibold, size::SMALL, small));
    for (at, tile) in tiles.iter().enumerate() {
        let column = at % columns;
        let row = at / columns;
        #[expect(clippy::cast_precision_loss, reason = "a handful of tiles")]
        let x = rect.min.x + BOARD_SIDE + column as f32 * (each + TILE_GAP);
        #[expect(clippy::cast_precision_loss, reason = "a few rows")]
        let y = rect.min.y + 1.0 + BOARD_TOP + row as f32 * (tile_height() + TILE_ROW_GAP);
        // A tile is an item of the list.
        crate::shell::access::item(
            ui,
            Id::NULL.with(("hwcockpit board value", at)),
            Rect::from_min_size(pos2(x, y), vec2(each, tile_height())),
        );
        let baseline = y + label_baseline;
        // The kind's glyph, its foot on the label's baseline (a glyph drawn
        // from its paths has no baseline of its own).
        icons::paint(
            ui,
            icon_of(tile.kind),
            Rect::from_min_size(pos2(x, baseline - GLYPH), vec2(GLYPH, GLYPH)),
            palette.ink_faint,
        );
        let name = Clipped::new(
            painter,
            &tile.name.to_uppercase(),
            Face::Semibold,
            size::SMALL,
            CAPS_SPACING,
            palette.ink_faint,
            each - GLYPH - look::SPACE[1],
        );
        name.text
            .paint_on_baseline(painter, x + GLYPH + look::SPACE[1], baseline);
        let value_top =
            y + label_baseline + (small - baseline_in(Face::Semibold, size::SMALL, small)) + 1.0;
        Text::new(
            painter,
            &super::figures::said(tile.value, tile.kind, words),
            Face::Mono,
            size::HEAD,
            0.0,
            palette.ink,
        )
        .paint_in_line(painter, pos2(x, value_top), line_height(size::HEAD));
    }
}

/// A kind's glyph.
fn icon_of(kind: &str) -> Icon {
    match kind {
        "temperature" => Icon::Temperature,
        "speed" => Icon::Speed,
        "voltage" => Icon::Voltage,
        _ => Icon::Data,
    }
}

#[cfg(test)]
mod words_said {
    //! The words the band says to a screen reader, which come with the
    //! window's accessibility tree, and in the sheets its marks open: each
    //! catalogue has them.

    use crate::words::Speech;
    use crate::words::locale::Locale;

    #[test]
    fn the_band_s_words_for_a_screen_reader_are_in_both_catalogues() {
        for language in ["de", "en"] {
            let speech = Speech::new(Locale::restore(Some(language), None, "de-DE"));
            for said in [
                speech.rule_active_why(),
                speech.board_values(),
                speech.control_duty(),
                speech.control_speed(),
                speech.control_source(),
                speech.regulation_outputs(),
                speech.trouble_foreign(),
                speech.trouble_full(),
                speech.needs_operate_release(),
                speech.needs_operate_resume(),
                speech.active_profile(),
            ] {
                assert!(!said.is_empty(), "{language}");
            }
            assert!(speech.output_opens("CPU-Lüfter").contains("CPU-Lüfter"));
            assert!(speech.board_show("SYSTIN").contains("SYSTIN"));
            assert!(speech.board_rename("SYSTIN").contains("SYSTIN"));
            assert!(speech.open_page("Prozessor").contains("Prozessor"));
        }
    }
}

#[cfg(test)]
#[cfg(feature = "mock")]
mod pressed {
    //! The band against the made-up service: the
    //! lists' names, and the curve on an output's card, which leads to it.

    use egui::accesskit::Role;

    use crate::shell::State;
    use crate::shell::route::Page;

    fn press(
        ctx: &egui::Context,
        model: &crate::model::Model,
        state: &mut State,
        at: egui::Pos2,
        time: &mut f64,
    ) {
        use egui::{Event, Modifiers, PointerButton};
        let button = |pressed| Event::PointerButton {
            pos: at,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        };
        for events in [
            vec![Event::PointerMoved(at)],
            vec![button(true)],
            vec![button(false)],
            vec![],
        ] {
            *time += 0.1;
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(1240.0, 1200.0),
                )),
                time: Some(*time),
                events,
                ..egui::RawInput::default()
            };
            let mut output = ctx.run_ui(input, |ui| {
                crate::app::content(ui, model, state, crate::shell::Window::default());
            });
            output.textures_delta.clear();
        }
    }

    /// The band is worked out once a pass and
    /// handed to its height, its drawing and the hour's charts, not worked
    /// out again for each of them.
    #[test]
    fn the_band_is_worked_out_once_a_pass() {
        let mut window = crate::testing::Opening::default()
            .size(1240.0, 2000.0)
            .open();
        assert!(window.model.layout.is_some(), "the band is drawn");
        let passes = window.ctx().cumulative_pass_nr();
        let built = super::BANDS_BUILT.with(std::cell::Cell::get);
        window.run(3);
        let passes = window.ctx().cumulative_pass_nr() - passes;
        let built = super::BANDS_BUILT.with(std::cell::Cell::get) - built;
        assert!(passes >= 3, "{passes}");
        assert_eq!(u64::try_from(built).ok(), Some(passes));
    }

    #[test]
    fn the_lists_are_named_and_the_curve_on_a_card_leads_to_it() {
        use crate::mock::address::Address;
        let speech = crate::words::Speech::new(crate::words::locale::Locale::restore(
            Some("de"),
            None,
            "de-DE",
        ));
        let model = crate::mock::model_at("2026-10-12T07:06:00Z", 5, 100, Address::PLAIN, &*speech)
            .unwrap_or_else(|| panic!("the made-up service answers"));
        let mut state = State::from_preferences(&crate::preferences::Preferences {
            last_page: Some("#/".to_owned()),
            ..crate::preferences::Preferences::default()
        });
        state.speech = speech;
        let ctx = egui::Context::default();
        crate::look::apply(&ctx, true);
        let mut time = 1.0;
        let read = |state: &mut State, time: &mut f64| {
            *time += 0.1;
            crate::shell::access::tests::window_read(
                &ctx,
                &model,
                state,
                *time,
                egui::vec2(1240.0, 1200.0),
            )
        };
        read(&mut state, &mut time);
        let tree = read(&mut state, &mut time);
        for name in [speech.regulation_outputs(), speech.board_values()] {
            assert!(
                tree.iter()
                    .any(|(role, said, _)| *role == Role::List && said == name),
                "{name} in {tree:#?}"
            );
        }
        // The first card's curve, a link by its name.
        let curve = model
            .profiles
            .as_ref()
            .and_then(|profiles| profiles.stored.as_ref())
            .and_then(|stored| {
                let config = &stored.0.config;
                let active = config.active_profile.as_deref()?;
                let profile = config
                    .profiles
                    .iter()
                    .find(|profile| profile.id == active)?;
                profile.assignments.values().find_map(|mode| match mode {
                    hwcockpit_config::Mode::Curve { curve } => Some(curve.clone()),
                    _ => None,
                })
            })
            .unwrap_or_else(|| panic!("an output that follows a curve"));
        let named = model
            .profiles
            .as_ref()
            .and_then(|profiles| profiles.stored.as_ref())
            .and_then(|stored| {
                stored
                    .0
                    .config
                    .curves
                    .iter()
                    .find(|each| each.id() == curve)
                    .map(|each| each.name().to_owned())
            })
            .unwrap_or_default();
        let Some((_, _, Some(link))) = tree
            .iter()
            .find(|(role, said, _)| *role == Role::Link && *said == named)
            .cloned()
        else {
            panic!("the link to {named} in {tree:#?}");
        };
        #[expect(clippy::cast_possible_truncation, reason = "a point on the screen")]
        let at = egui::pos2(
            f64::midpoint(link.x0, link.x1) as f32,
            f64::midpoint(link.y0, link.y1) as f32,
        );
        press(&ctx, &model, &mut state, at, &mut time);
        assert_eq!(state.route.page(), Page::Curves);
        assert_eq!(
            state.curve_editor.curves.chosen.as_deref(),
            Some(curve.as_str())
        );
    }
}
