// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The card "Notfallregel" of the settings page: at which temperature the
//! emergency rule takes over, where it lets go, and how long it waits
//! (ADR-0142), its arithmetic in `thresholds.rs`.
//!
//! **Two descriptions of the rule meet here**, and the card keeps them
//! apart: what runs is the service's to say (`system.info`: the rule as it
//! runs, what the machine gives beside it, the bounds it may be set within),
//! and every figure printed on this card is one of those; what was chosen is
//! the configuration's (no `safety.emergency` is "Automatisch", the three
//! values "Eigene Werte"). Nothing is applied here ahead of the service: a
//! save writes the configuration, the bridge asks the service to describe
//! itself again before it answers (`described_again` in `bridge.rs`), and
//! where the two still do not fit the card says so (`apart`). What the rule
//! does by itself is said always (ADR-0142).
//!
//! **The states**: no description yet - which of the two, no service or no
//! answer; no rule - the warning's own words, nothing offered; a service
//! from before ADR-0142 - what runs, and that it offers no more; otherwise
//! the choice, the three fields while own values are chosen, and the button
//! that stores, locked with the reason printed without a service, before the
//! configuration has been read, and without the right "Verwalten"
//! (`locked`).
//!
//! **The fields** hold what was typed from the first key on (`typed`), in
//! the unit chosen, and hand on a number nobody touched as it is stored
//! (ADR-0115): showing a value never writes it. A field the service refused
//! says the finding under it in the window's words (`issues.rs`), framed in
//! `bad`, and the first such field takes the keyboard. Enter in a field
//! stores as the button does - the card is a form.
//!
//! The fields step by one between the service's bounds, in the unit the
//! field takes, with the arrow keys and the spin buttons (`number_field.rs`),
//! and what they step to is typed into the field at once.
//!
//! A field is described by its hint, the reading under it and the finding
//! about it, and marked invalid while it has one. **Not built yet**, and said
//! where it would be: the save button described by why it cannot be
//! pressed.

#![expect(
    clippy::indexing_slicing,
    reason = "indexes from before the lint; replaced by `get` and iterators when this file is next worked on"
)]
use egui::{Id, Key, Rect, Stroke, StrokeKind, Ui, pos2, vec2};
use hwcockpit_ipc::{EmergencyInfo, SystemInfo};

use super::action::{self, Kind};
use super::thresholds::{
    Field, Thresholds, agrees, as_thresholds, entry_fits, field_of, same_thresholds,
};
use crate::bridge::{Failure, FailureCode};
use crate::components::choice::{self, Row};
use crate::components::number_field;
use crate::components::settings_row::{self, Hint, Shape, Words as RowWords};
use crate::look::{Palette, SPACE, size};
use crate::shell::State;
use crate::shell::text::{Face, Text, line_height};
use crate::shell::toasts::{ToastKind, Toasts};
use crate::shell::{radius, snapped};
use crate::words::Words;
use crate::words::locale::Locale;

/// The two ways the thresholds are decided.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Way {
    Auto,
    Own,
}

/// What a field holds that the card keeps: nothing nobody typed, or what
/// was typed - a number, or nothing for a field that was emptied.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub(super) enum Entry {
    #[default]
    Untouched,
    Typed(Option<f64>),
}

/// The thresholds as stored: not read yet, nothing set, or the three.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) enum Stored {
    NotRead,
    Auto,
    Own(Thresholds),
}

impl Stored {
    /// What is set, where something is.
    fn set(self) -> Option<Thresholds> {
        match self {
            Self::Own(set) => Some(set),
            Self::NotRead | Self::Auto => None,
        }
    }
}

/// What a save stores: the section given back to the machine, or the three
/// values.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum Setting {
    Auto,
    Own(Thresholds),
}

impl Setting {
    /// The thresholds the configuration holds after it.
    pub(super) fn thresholds(self) -> Option<Thresholds> {
        match self {
            Self::Auto => None,
            Self::Own(set) => Some(set),
        }
    }
}

/// What the card keeps from frame to frame.
#[derive(Debug, Default)]
pub(super) struct Rule {
    /// The way picked and not stored yet - only the pick, never a copy of
    /// what is stored (`picked`).
    picked: Option<Way>,
    /// What was typed into each field and not stored yet, in the unit
    /// shown: a number, nothing for a field that was emptied - and none for
    /// a field nobody touched (`typed`).
    typed: [Entry; 3],
    /// Whether a save is on its way.
    busy: bool,
    /// What the service found wrong with a value, by the field it is about
    /// (`findings`), kept until the field is changed or the next save.
    findings: [Option<String>; 3],
    /// The field that takes the keyboard on the next frame, after a refusal.
    focus: Option<Field>,
}

/// What the card reads.
#[derive(Debug, Clone, Copy)]
pub(super) struct Facts<'a> {
    /// Whether the service can be asked at all.
    pub(super) connected: bool,
    /// Whether this session holds the right "Verwalten".
    pub(super) can_manage: bool,
    /// What the service said about itself, once it has said it.
    pub(super) info: Option<&'a SystemInfo>,
    /// The thresholds as stored.
    pub(super) thresholds: Stored,
}

/// What the card reckons from its facts and its typing.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Reckoned {
    /// The way the card shows: the pick, else what is stored.
    pub(super) way: Option<Way>,
    /// What each field holds, in the unit shown; none is an empty field.
    pub(super) shown: [Option<f64>; 3],
    /// The thresholds the fields amount to, nothing while one is empty.
    pub(super) wanted: Option<Thresholds>,
    /// Whether the card holds something other than what is stored.
    pub(super) changed: bool,
    /// Why nothing can be changed right now, where something stops it.
    pub(super) locked: Option<String>,
    /// Why the button refuses: the lock, or a field left empty.
    pub(super) refused: Option<String>,
    /// Whether there is something to store and nothing in the way of it.
    pub(super) ready: bool,
    /// What the two descriptions say of each other where they do not fit.
    pub(super) apart: Option<String>,
}

impl Facts<'_> {
    /// The rule as it runs; none where there is none, or no answer yet.
    fn rule(&self) -> Option<&EmergencyInfo> {
        self.info.and_then(|info| info.emergency.as_ref())
    }
}

impl Rule {
    /// Whether a save is on its way.
    pub(super) fn busy(&self) -> bool {
        self.busy
    }

    /// What the card reckons now (`way`, `shown`, `wanted`, `changed`,
    /// `locked`, `refused`, `ready`, `apart`).
    pub(super) fn reckon(&self, facts: &Facts<'_>, locale: &Locale, words: &dyn Words) -> Reckoned {
        let rule = facts.rule();
        let by_itself = rule.and_then(|rule| rule.by_itself.as_ref());
        let bounds = rule.and_then(|rule| rule.bounds.as_ref());
        let read = facts.thresholds != Stored::NotRead;
        let set = facts.thresholds.set();
        let stored_way = match facts.thresholds {
            Stored::NotRead => None,
            Stored::Auto => Some(Way::Auto),
            Stored::Own(_) => Some(Way::Own),
        };
        let way = self.picked.or(stored_way);
        // What the fields start from: what is stored, else what the rule does
        // by itself (ADR-0142).
        let base = set.or_else(|| {
            by_itself.map(|by| as_thresholds(by.enter_celsius, by.exit_celsius, by.hold_s))
        });
        let field = |at: usize, from: &dyn Fn(Thresholds) -> f64| match self.typed[at] {
            Entry::Typed(typed) => typed,
            Entry::Untouched => base.map(from),
        };
        let shown = [
            field(0, &|base| locale.to_field(base.enter_celsius)),
            field(1, &|base| locale.to_field_delta(base.exit_below_kelvin)),
            field(2, &|base| base.hold_s),
        ];
        // A field nobody touched hands on the stored number itself, not the
        // one the field shows rounded.
        let wanted = base.and_then(|base| {
            let enter = match self.typed[0] {
                Entry::Untouched => Some(base.enter_celsius),
                Entry::Typed(typed) => typed.map(|value| locale.from_shown(value)),
            };
            let below = match self.typed[1] {
                Entry::Untouched => Some(base.exit_below_kelvin),
                Entry::Typed(typed) => typed.map(|value| locale.from_shown_delta(value)),
            };
            let hold = match self.typed[2] {
                Entry::Untouched => Some(base.hold_s),
                Entry::Typed(typed) => typed,
            };
            Some(Thresholds {
                enter_celsius: enter?,
                exit_below_kelvin: below?,
                hold_s: hold?,
            })
        });
        let incomplete = way == Some(Way::Own) && wanted.is_none();
        let changed = match (way, stored_way) {
            (Some(way), Some(stored)) => {
                way != stored
                    || (way == Way::Own && !same_thresholds(wanted.as_ref(), set.as_ref()))
            }
            _ => false,
        };
        let locked = if !facts.connected {
            Some(words.setting_needs_service())
        } else if !read {
            Some(words.setting_not_read())
        } else if !facts.can_manage {
            Some(words.needs_manage_rule())
        } else {
            None
        };
        let refused = locked.or(incomplete.then(|| words.rule_incomplete()));
        let ready = refused.is_none() && changed && !self.busy;
        let apart = match (rule, bounds) {
            (Some(rule), Some(bounds))
                if read && facts.connected && !self.busy && !agrees(rule, set.as_ref()) =>
            {
                Some(match set {
                    Some(set) if rule.basis != "set" && !entry_fits(&set, bounds) => words
                        .rule_set_refused(
                            f64::from(bounds.enter_min_celsius),
                            f64::from(bounds.enter_max_celsius),
                        ),
                    _ => words.rule_stored_not_reported().to_owned(),
                })
            }
            _ => None,
        };
        Reckoned {
            way,
            shown,
            wanted,
            changed,
            locked: locked.map(str::to_owned),
            refused: refused.map(str::to_owned),
            ready,
            apart,
        }
    }

    /// Takes a way as the pick. Going back to "Automatisch" lets go of what
    /// was typed (`choose`).
    pub(super) fn choose(&mut self, chosen: Way) {
        self.picked = Some(chosen);
        if chosen == Way::Auto {
            self.typed = [Entry::Untouched; 3];
            self.findings = Default::default();
        }
    }

    /// Takes what a field holds, and lets go of the finding about it.
    pub(super) fn typed_into(&mut self, field: Field, value: Option<f64>) {
        let at = field.index();
        if self.typed[at] != Entry::Typed(value) {
            self.typed[at] = Entry::Typed(value);
            self.findings[at] = None;
        }
    }

    /// Starts a save, where there is something to store (`save`): says what
    /// goes to the configuration - the three values, or the section given
    /// back to the machine.
    pub(super) fn save(&mut self, reckoned: &Reckoned) -> Option<Setting> {
        if !reckoned.ready {
            return None;
        }
        let setting = match reckoned.way? {
            Way::Own => Setting::Own(reckoned.wanted?),
            Way::Auto => Setting::Auto,
        };
        self.busy = true;
        self.findings = Default::default();
        Some(setting)
    }

    /// The save went through: said, and only now are the pick and the typing
    /// let go - what is stored has been read back by then.
    pub(super) fn stored(
        &mut self,
        next: Setting,
        toasts: &mut Toasts,
        now: f64,
        words: &dyn Words,
    ) {
        self.busy = false;
        toasts.show(
            ToastKind::Ok,
            words.rule_stored(next != Setting::Auto),
            None,
            now,
        );
        self.picked = None;
        self.typed = [Entry::Untouched; 3];
    }

    /// The save was refused: a value outside its bounds is said at its
    /// field in the finding's own words, and the first such field takes the
    /// keyboard; what was typed stays, so trying again is one press.
    pub(super) fn failed(
        &mut self,
        failure: &Failure,
        toasts: &mut Toasts,
        now: f64,
        words: &dyn Words,
        locale: &Locale,
    ) {
        self.busy = false;
        let mut said: [Option<String>; 3] = Default::default();
        for issue in crate::curves::editor::issues_of(failure) {
            // The first finding of a field stands for it.
            if let Some(field) = field_of(&issue.path)
                && said[field.index()].is_none()
            {
                said[field.index()] = Some(crate::words::issues::issue_said(&issue, locale));
            }
        }
        let first = Field::ALL
            .into_iter()
            .find(|field| said[field.index()].is_some());
        self.findings = said;
        self.focus = first;
        let code = failure.code.to_string();
        // "Said at its field" only where a field says it.
        let hint = if failure.code == FailureCode::ValidationFailed && first.is_none() {
            words.save_problem(&code)
        } else {
            words.rule_refusal(&code)
        };
        toasts.show(ToastKind::Crit, words.rule_not_changed(), Some(&hint), now);
    }
}

/// The unit's box: at least 1.4 em of `size::SMALL`, so that
/// the numbers of the three rows stand in one column.
fn unit_width(ui: &Ui, unit: &str) -> f32 {
    let text = Text::new(
        ui.painter(),
        unit,
        Face::Body,
        size::SMALL,
        0.0,
        egui::Color32::PLACEHOLDER,
    );
    text.width().max(1.4 * size::SMALL)
}

/// The number and its unit as one control: the field, the
/// unit 6 px after it.
fn field_width(ui: &Ui, unit: &str) -> f32 {
    number_field::WIDTH + SPACE[2] + unit_width(ui, unit)
}

/// A field that takes no keys: switched off (`disabled`) at 45 %, or held
/// for the length of a save (`readonly`) as it stands.
fn still_field(ui: &Ui, rect: Rect, shown: &str, faded: bool, palette: &Palette) {
    let fade = |colour: egui::Color32| {
        if faded {
            colour.gamma_multiply(0.45)
        } else {
            colour
        }
    };
    let boxed = snapped(ui, rect);
    let painter = ui.painter();
    painter.rect_filled(boxed, radius(4.0), fade(palette.bg_sunken));
    painter.rect_stroke(
        boxed,
        radius(4.0),
        Stroke::new(1.0, fade(palette.line_strong)),
        StrokeKind::Inside,
    );
    let line = line_height(size::TEXT);
    Text::new(
        painter,
        shown,
        Face::Mono,
        size::TEXT,
        0.0,
        fade(palette.ink),
    )
    .paint_in_line(
        painter,
        pos2(rect.min.x + 1.0 + SPACE[2], rect.center().y - line / 2.0),
        line,
    );
}

/// A number as the field shows it, nothing for an empty one.
fn field_text(value: Option<f64>) -> String {
    #[expect(clippy::cast_possible_truncation, reason = "a field's number")]
    value.map_or_else(String::new, |value| number_field::shown(value as f32))
}

/// Draws the card's body from `top` - under its head -, `width` wide; says
/// where it ends.
#[expect(
    clippy::too_many_arguments,
    clippy::too_many_lines,
    reason = "the card's states and rows in the document's order, and the frame's state"
)]
pub(super) fn body(
    ui: &Ui,
    id: Id,
    left: f32,
    top: f32,
    width: f32,
    card: &mut Rule,
    facts: &Facts<'_>,
    palette: &Palette,
    state: &mut State,
) -> (f32, Option<Setting>) {
    let speech = state.speech;
    let words: &dyn Words = &*speech;
    let locale = *speech.locale();
    let inner_left = left + SPACE[6];
    let inner = width - 2.0 * SPACE[6];
    let Some(rule) = facts.rule() else {
        // Nothing to set: which of the two waits, or the warning's words.
        let mut hints: Vec<String> = Vec::new();
        if facts.info.is_none() {
            hints.push(
                if facts.connected {
                    words.setting_not_read()
                } else {
                    words.setting_needs_service()
                }
                .to_owned(),
            );
        } else {
            hints.push(words.warning("emergency_unarmed"));
            if let Some(why) = words.warning_why("emergency_unarmed") {
                hints.push(why.to_owned());
            }
            hints.push(words.rule_nothing_to_set().to_owned());
        }
        let hints: Vec<Hint<'_>> = hints.iter().map(|hint| Hint::of(hint)).collect();
        let bottom =
            settings_row::paint_sentences(ui, &hints, inner_left, top + SPACE[5], inner, palette);
        return (bottom + SPACE[5], None);
    };
    let (Some(by_itself), Some(bounds)) = (rule.by_itself.as_ref(), rule.bounds.as_ref()) else {
        // A service from before ADR-0142: what runs, and nothing to set.
        let in_force = format!(
            "{} {}",
            words.rule_in_force(
                f64::from(rule.enter_celsius),
                f64::from(rule.hold_s),
                f64::from(rule.exit_celsius)
            ),
            words.rule_basis(&rule.basis, None)
        );
        let hints = [
            Hint::of(words.rule_what()),
            Hint::of(&in_force),
            Hint::of(words.rule_older_service()),
        ];
        let bottom =
            settings_row::paint_sentences(ui, &hints, inner_left, top + SPACE[5], inner, palette);
        return (bottom + SPACE[5], None);
    };
    // Typed from the first key on: what a field holds while
    // it has the keyboard is the card's, before the field is done.
    for field in Field::ALL {
        if let Some(text) =
            ui.data(|data| data.get_temp::<String>(id.with(field.index()).with("typed")))
        {
            card.typed_into(field, number_field::typed_number(&text));
        }
    }
    let reckoned = card.reckon(facts, &locale, words);
    let mut save = false;
    let mut y = top;

    // The choice, with what the rule is, does by itself and does now.
    let ways = [
        words.rule_automatic().to_owned(),
        words.rule_own().to_owned(),
    ];
    let (_, whole) = choice::placed(ui.painter(), pos2(0.0, 0.0), f32::INFINITY, &ways);
    let by_itself_said = format!(
        "{} {}",
        words.rule_by_itself(
            f64::from(by_itself.enter_celsius),
            f64::from(by_itself.hold_s),
            f64::from(by_itself.exit_celsius)
        ),
        words.rule_basis(&by_itself.basis, None)
    );
    let in_force = if rule.basis == "set" {
        words.rule_own_in_force(
            f64::from(rule.enter_celsius),
            f64::from(rule.hold_s),
            f64::from(rule.exit_celsius),
        )
    } else {
        words.rule_by_itself_in_force().to_owned()
    };
    let mut about = vec![
        Hint::of(words.rule_what()),
        Hint::of(&by_itself_said),
        Hint::of(&in_force),
    ];
    if let Some(apart) = &reckoned.apart {
        about.push(Hint::overridden(apart));
    }
    let row = settings_row::lay_shaped(
        ui,
        left,
        y,
        width,
        true,
        &RowWords {
            label: words.rule_thresholds(),
            tag: None,
            about: &about,
            below: None,
            more: 0.0,
        },
        &[],
        Shape::Single {
            width: whole.width(),
            foot: false,
        },
        choice::height(),
        palette,
    );
    settings_row::paint(ui, &row, palette);
    let index = |way: Way| match way {
        Way::Auto => 0,
        Way::Own => 1,
    };
    let (picked, _) = choice::show_held(
        ui,
        id.with("ways"),
        row.control.min,
        row.control.width(),
        &ways,
        &Row {
            chosen: reckoned.way.map(index),
            busy: card.busy.then(|| reckoned.way.map(index)).flatten(),
            disabled: reckoned.locked.is_some(),
        },
        palette,
        &mut state.focus,
    );
    // Named by what it chooses (`RULE_THRESHOLDS`) and described by the
    // card's three sentences.
    choice::name(ui, id.with("ways"), words.rule_thresholds());
    choice::describe(
        ui,
        id.with("ways"),
        &about
            .iter()
            .map(|hint| hint.says.to_owned())
            .collect::<Vec<_>>(),
    );
    if let Some(picked) = picked {
        card.choose(if picked == 0 { Way::Auto } else { Way::Own });
    }
    y += row.height;

    // The three fields while own values are chosen, in the order the rule
    // works in; their bounds are the service's, in the unit the field takes.
    if reckoned.way == Some(Way::Own) {
        let exit_at = reckoned
            .wanted
            .map(|wanted| wanted.enter_celsius - wanted.exit_below_kelvin);
        let reading = exit_at.map_or_else(
            || words.rule_below_enter().to_owned(),
            |exit| words.rule_exits_below(exit),
        );
        let rows = [
            (
                Field::Enter,
                words.rule_enter(),
                words.rule_enter_hint(
                    f64::from(bounds.enter_min_celsius),
                    f64::from(bounds.enter_max_celsius),
                ),
                locale.temperature_symbol(),
                None,
                (
                    locale.to_field(f64::from(bounds.enter_min_celsius)),
                    locale.to_field(f64::from(bounds.enter_max_celsius)),
                ),
            ),
            (
                Field::Exit,
                words.rule_exit(),
                words.rule_exit_hint(
                    f64::from(bounds.exit_below_min_kelvin),
                    f64::from(bounds.exit_below_max_kelvin),
                ),
                locale.delta_symbol(),
                Some(reading.as_str()),
                (
                    locale.to_field_delta(f64::from(bounds.exit_below_min_kelvin)),
                    locale.to_field_delta(f64::from(bounds.exit_below_max_kelvin)),
                ),
            ),
            (
                Field::Hold,
                words.rule_hold(),
                words.rule_hold_hint(f64::from(bounds.hold_max_s)),
                words.rule_seconds(),
                None,
                (0.0, f64::from(bounds.hold_max_s)),
            ),
        ];
        for (field, name, hint, unit, reading, (min, max)) in rows {
            let finding = card.findings[field.index()].clone();
            let mut below: Vec<Hint<'_>> = Vec::new();
            if let Some(reading) = reading {
                below.push(Hint::of(reading));
            }
            if let Some(finding) = &finding {
                below.push(Hint::finding(finding, true));
            }
            let about = [Hint::of(&hint)];
            let row = settings_row::lay_shaped(
                ui,
                left,
                y,
                width,
                false,
                &RowWords {
                    label: name,
                    tag: None,
                    about: &about,
                    below: None,
                    more: 0.0,
                },
                &below,
                Shape::Single {
                    width: field_width(ui, unit),
                    foot: false,
                },
                number_field::HEIGHT,
                palette,
            );
            settings_row::paint(ui, &row, palette);
            let rect = Rect::from_min_size(
                row.control.min,
                vec2(number_field::WIDTH, number_field::HEIGHT),
            );
            let field_id = id.with(field.index());
            let shown = field_text(reckoned.shown[field.index()]);
            if reckoned.locked.is_some() || card.busy {
                still_field(ui, rect, &shown, reckoned.locked.is_some(), palette);
            } else {
                if card.focus == Some(field) {
                    card.focus = None;
                    state.focus.give(ui, field_id);
                }
                if let Some(done) = number_field::show_typed(
                    ui,
                    field_id,
                    rect,
                    &shown,
                    number_field::Spin::by(1.0).within(Some(min), Some(max)),
                    palette,
                    &mut state.focus,
                ) {
                    card.typed_into(field, number_field::typed_number(&done));
                    // Enter in a field stores, as the button does.
                    if ui.input(|input| input.key_pressed(Key::Enter)) {
                        save = true;
                    }
                }
                // Described by its hint, the reading where there is one and
                // the finding where the service refused it, and invalid
                // then.
                crate::shell::access::pointed(
                    ui,
                    field_id,
                    finding.is_some(),
                    &std::iter::once(hint.clone())
                        .chain(reading.map(str::to_owned))
                        .chain(finding.clone())
                        .collect::<Vec<_>>(),
                );
                // A value the service refused: the frame says which field.
                if finding.is_some() {
                    ui.painter().rect_stroke(
                        snapped(ui, rect),
                        radius(4.0),
                        Stroke::new(1.0, palette.bad),
                        StrokeKind::Inside,
                    );
                }
            }
            // The unit on the number's baseline, in the faint ink.
            let line = line_height(size::TEXT);
            let baseline = rect.center().y - line / 2.0
                + crate::shell::text::baseline_in(Face::Mono, size::TEXT, line);
            Text::new(
                ui.painter(),
                unit,
                Face::Body,
                size::SMALL,
                0.0,
                palette.ink_faint,
            )
            .paint_on_baseline(ui.painter(), rect.max.x + SPACE[2], baseline);
            y += row.height;
        }
    }

    // The foot: why the card cannot be stored, and the button that stores
    // it, under the hairline the rows are parted by.
    ui.painter().rect_filled(
        snapped(ui, Rect::from_min_size(pos2(left, y), vec2(width, 1.0))),
        0.0,
        palette.line_soft,
    );
    let foot_top = y + 1.0 + SPACE[5];
    let word = if card.busy {
        words.saving()
    } else {
        words.rule_save()
    };
    let button = action::button_size(ui, word, Kind::Plain);
    // The reason takes what the button does not need, 24 em at least, and
    // the button goes under it where the two do not fit; at the left edge
    // where a row's control goes under its words.
    let narrow = inner < 24.0 * size::BODY + 20.0 + settings_row::CONTROL;
    let mut bottom = foot_top;
    let button_top;
    if let Some(refused) = &reckoned.refused {
        let beside = 24.0 * size::BODY + 20.0 + button.x <= inner;
        let notes = if beside {
            inner - 20.0 - button.x
        } else {
            inner
        };
        let end = settings_row::paint_sentences(
            ui,
            &[Hint::of(refused)],
            inner_left,
            foot_top,
            notes,
            palette,
        );
        if beside {
            button_top = foot_top;
            bottom = end.max(foot_top + button.y);
        } else {
            button_top = end + SPACE[5];
            bottom = button_top + button.y;
        }
    } else {
        button_top = foot_top;
        bottom = bottom.max(foot_top + button.y);
    }
    let button_left = if narrow {
        inner_left
    } else {
        inner_left + inner - button.x
    };
    if action::button(
        ui,
        id.with("save"),
        pos2(button_left, button_top),
        word,
        Kind::Plain,
        !reckoned.ready,
        card.busy,
        palette,
        state,
    ) {
        save = true;
    }
    // Why it cannot be stored, the button's description where it says so.
    if let Some(refused) = &reckoned.refused {
        crate::shell::access::pointed(ui, id.with("save"), false, std::slice::from_ref(refused));
    }
    let change = if save { card.save(&reckoned) } else { None };
    (bottom + SPACE[5], change)
}

#[cfg(test)]
mod tests {
    //! What the card shows and offers in each
    //! state, what a save sends, and what a refusal says where.

    use serde_json::json;

    use super::*;
    use crate::words::Speech;
    use crate::words::locale::Unit;

    /// What the service says on a machine with a limit of 110 °C, by itself
    /// entering at 105, with own values where `set` says so.
    fn info(set: Option<(f32, f32, f32)>) -> SystemInfo {
        let by_itself = json!({ "enter_celsius": 105, "exit_celsius": 95, "hold_s": 10, "basis": "near_limit" });
        let (enter, exit, hold, basis) = set
            .map_or((105.0, 95.0, 10.0, "near_limit"), |(enter, below, hold)| {
                (enter, enter - below, hold, "set")
            });
        let mut value = json!({
            "service": "0.1.0", "protocol": 1, "driver": { "usable": true },
            "chips": [], "warnings": [],
        });
        value["emergency"] = json!({
            "sources": ["cpu/0/temp/package"], "enter_celsius": enter, "exit_celsius": exit,
            "hold_s": hold, "basis": basis, "by_itself": by_itself,
            "bounds": { "enter_min_celsius": 60, "enter_max_celsius": 110,
                        "exit_below_min_kelvin": 5, "exit_below_max_kelvin": 30, "hold_max_s": 60 },
        });
        serde_json::from_value(value).expect("a description")
    }

    fn facts(info: &SystemInfo, thresholds: Stored, manage: bool) -> Facts<'_> {
        Facts {
            connected: true,
            can_manage: manage,
            info: Some(info),
            thresholds,
        }
    }

    fn at(enter: f64, below: f64, hold: f64) -> Thresholds {
        Thresholds {
            enter_celsius: enter,
            exit_below_kelvin: below,
            hold_s: hold,
        }
    }

    #[test]
    fn by_itself_it_shows_automatic_no_field_and_nothing_to_store() {
        let words = Speech::default();
        let info = info(None);
        let card = Rule::default();
        let reckoned = card.reckon(&facts(&info, Stored::Auto, true), &Locale::GERMAN, &*words);
        assert_eq!(reckoned.way, Some(Way::Auto));
        assert!(!reckoned.changed && !reckoned.ready);
        assert_eq!(reckoned.apart, None);
        assert_eq!(reckoned.locked, None);
    }

    #[test]
    fn own_values_begin_at_what_the_rule_does_by_itself_and_are_stored_as_three() {
        let words = Speech::default();
        let info = info(None);
        let mut card = Rule::default();
        card.choose(Way::Own);
        let facts = facts(&info, Stored::Auto, true);
        let reckoned = card.reckon(&facts, &Locale::GERMAN, &*words);
        assert_eq!(reckoned.shown, [Some(105.0), Some(10.0), Some(10.0)]);
        assert!(reckoned.ready);
        card.typed_into(Field::Enter, Some(98.0));
        card.typed_into(Field::Hold, Some(20.0));
        let reckoned = card.reckon(&facts, &Locale::GERMAN, &*words);
        assert_eq!(
            card.save(&reckoned),
            Some(Setting::Own(at(98.0, 10.0, 20.0)))
        );
        assert!(card.busy);
        // Nothing more while it is on its way.
        let reckoned = card.reckon(&facts, &Locale::GERMAN, &*words);
        assert!(!reckoned.ready);
    }

    #[test]
    fn an_emptied_field_refuses_the_save_and_says_why() {
        let words = Speech::default();
        let info = info(None);
        let mut card = Rule::default();
        card.choose(Way::Own);
        card.typed_into(Field::Exit, None);
        let reckoned = card.reckon(&facts(&info, Stored::Auto, true), &Locale::GERMAN, &*words);
        assert_eq!(reckoned.wanted, None);
        assert_eq!(reckoned.refused.as_deref(), Some(words.rule_incomplete()));
        assert_eq!(card.save(&reckoned), None);
    }

    #[test]
    fn a_number_nobody_touched_is_handed_on_as_stored() {
        let words = Speech::default();
        let stored = at(97.777_78, 10.0, 10.0);
        let info = info(Some((97.777_78, 10.0, 10.0)));
        let mut card = Rule::default();
        card.typed_into(Field::Hold, Some(15.0));
        let reckoned = card.reckon(
            &facts(&info, Stored::Own(stored), true),
            &Locale::GERMAN,
            &*words,
        );
        assert_eq!(reckoned.shown[0], Some(97.78));
        assert_eq!(
            card.save(&reckoned),
            Some(Setting::Own(at(97.777_78, 10.0, 15.0)))
        );
    }

    #[test]
    fn giving_the_rule_back_removes_the_section_and_lets_go_of_the_typing() {
        let words = Speech::default();
        let info = info(Some((98.0, 12.0, 20.0)));
        let mut card = Rule::default();
        card.typed_into(Field::Enter, Some(90.0));
        card.choose(Way::Auto);
        assert_eq!(card.typed, [Entry::Untouched; 3]);
        let reckoned = card.reckon(
            &facts(&info, Stored::Own(at(98.0, 12.0, 20.0)), true),
            &Locale::GERMAN,
            &*words,
        );
        assert_eq!(card.save(&reckoned), Some(Setting::Auto));
        let mut toasts = Toasts::default();
        card.stored(Setting::Auto, &mut toasts, 0.0, &*words);
        assert_eq!(
            toasts.receipts().next().map(|toast| toast.title.as_str()),
            Some("Die Notfallregel entscheidet wieder automatisch.")
        );
        assert_eq!(card.picked, None);
    }

    #[test]
    fn a_refusal_is_said_at_its_field_and_the_first_takes_the_keyboard() {
        let words = Speech::default();
        let mut card = Rule::default();
        let mut toasts = Toasts::default();
        let failure = Failure::refused(hwcockpit_ipc::RpcError::with_data(
            hwcockpit_ipc::error_code::VALIDATION_FAILED,
            "validation_failed",
            json!({ "issues": [
                { "path": "safety.emergency.exit_below_kelvin", "message": "", "code": "out_of_range",
                  "params": { "min": 5, "max": 30, "found": 2, "unit": "kelvin" } },
                { "path": "safety.emergency.hold_s", "message": "", "code": "out_of_range",
                  "params": { "min": 0, "max": 60, "found": 90, "unit": "seconds" } },
                { "path": "curves[0]", "message": "something else" },
            ] }),
        ));
        card.busy = true;
        card.failed(&failure, &mut toasts, 0.0, &*words, &Locale::GERMAN);
        assert!(!card.busy);
        assert_eq!(card.findings[0], None);
        assert_eq!(
            card.findings[1].as_deref(),
            Some("Erlaubt sind 5 K bis 30 K; eingetragen ist 2 K.")
        );
        assert_eq!(
            card.findings[2].as_deref(),
            Some("Erlaubt sind 0 s bis 60 s; eingetragen ist 90 s.")
        );
        assert_eq!(card.focus, Some(Field::Exit));
        let said: Vec<_> = toasts.failures().cloned().collect();
        assert_eq!(said[0].title, "Notfallregel nicht geändert.");
        assert_eq!(
            said[0].hint.as_deref(),
            Some("Der Dienst hat die Werte abgelehnt – was nicht passt, steht am Feld.")
        );
        // Changed, the finding goes.
        card.typed_into(Field::Exit, Some(8.0));
        assert_eq!(card.findings[1], None);
        // A document refused for something else is said in every save's words.
        let other = Failure::refused(hwcockpit_ipc::RpcError::with_data(
            hwcockpit_ipc::error_code::VALIDATION_FAILED,
            "validation_failed",
            json!({ "issues": [ { "path": "curves[0]", "message": "x" } ] }),
        ));
        card.failed(&other, &mut toasts, 0.0, &*words, &Locale::GERMAN);
        let said: Vec<_> = toasts.failures().cloned().collect();
        assert_eq!(
            said[1].hint.as_deref(),
            Some(words.save_problem("validation_failed").as_str())
        );
    }

    #[test]
    fn a_card_that_cannot_be_changed_says_why_in_the_order_it_matters() {
        let words = Speech::default();
        let info = info(None);
        let card = Rule::default();
        let locked = |connected: bool, thresholds, manage| {
            card.reckon(
                &Facts {
                    connected,
                    can_manage: manage,
                    info: Some(&info),
                    thresholds,
                },
                &Locale::GERMAN,
                &*words,
            )
            .locked
        };
        assert_eq!(
            locked(true, Stored::Auto, false).as_deref(),
            Some(words.needs_manage_rule())
        );
        assert_eq!(
            locked(false, Stored::NotRead, false).as_deref(),
            Some(words.setting_needs_service())
        );
        assert_eq!(
            locked(true, Stored::NotRead, true).as_deref(),
            Some(words.setting_not_read())
        );
        // No choice shown as made before the configuration has been read.
        let reckoned = card.reckon(
            &facts(&info, Stored::NotRead, true),
            &Locale::GERMAN,
            &*words,
        );
        assert_eq!(reckoned.way, None);
    }

    #[test]
    fn what_is_stored_and_what_runs_are_said_where_they_do_not_fit() {
        let words = Speech::default();
        let card = Rule::default();
        // Own values stored, the service describes none.
        let running = info(None);
        let apart = card
            .reckon(
                &facts(&running, Stored::Own(at(98.0, 12.0, 20.0)), true),
                &Locale::GERMAN,
                &*words,
            )
            .apart;
        assert_eq!(apart.as_deref(), Some(words.rule_stored_not_reported()));
        // Nothing stored and the service still describes own values.
        let set = info(Some((98.0, 12.0, 20.0)));
        let apart = card
            .reckon(&facts(&set, Stored::Auto, true), &Locale::GERMAN, &*words)
            .apart;
        assert_eq!(apart.as_deref(), Some(words.rule_stored_not_reported()));
        // A stored entry this machine cannot follow names the bounds.
        let apart = card
            .reckon(
                &facts(&running, Stored::Own(at(130.0, 12.0, 20.0)), true),
                &Locale::GERMAN,
                &*words,
            )
            .apart;
        assert_eq!(
            apart.as_deref(),
            Some(
                "In der Konfiguration stehen eigene Werte, denen dieser Rechner nicht folgen kann: Der Eintritt liegt nicht zwischen 60 und 110 °C. Die Regel läuft deshalb von selbst."
            )
        );
        // Nothing of the kind where the two agree.
        let agreed = card
            .reckon(
                &facts(&set, Stored::Own(at(98.0, 12.0, 20.0)), true),
                &Locale::GERMAN,
                &*words,
            )
            .apart;
        assert_eq!(agreed, None);
    }

    /// In °F: the values and the bounds in
    /// the unit chosen, and what is typed in °F stored as °C and kelvin,
    /// unrounded.
    #[test]
    fn in_fahrenheit_the_fields_show_and_take_the_unit_chosen() {
        let words = Speech::new(Locale::GERMAN.in_unit(Unit::Fahrenheit));
        let locale = *words.locale();
        let info = info(None);
        let mut card = Rule::default();
        card.choose(Way::Own);
        let facts = facts(&info, Stored::Auto, true);
        let reckoned = card.reckon(&facts, &locale, &*words);
        assert_eq!(reckoned.shown, [Some(221.0), Some(18.0), Some(10.0)]);
        assert_eq!(
            words.rule_enter_hint(60.0, 110.0),
            "Ab dieser Temperatur des Prozessors übernimmt die Regel. Erlaubt sind 140 bis 230 °F – die obere Grenze gibt dieser Rechner vor."
        );
        assert_eq!(
            words.rule_exit_hint(5.0, 30.0),
            "So weit unter dem Eintritt lässt die Regel wieder los. Erlaubt sind 9 bis 54 °F."
        );
        card.typed_into(Field::Enter, Some(208.0));
        card.typed_into(Field::Exit, Some(9.0));
        let reckoned = card.reckon(&facts, &locale, &*words);
        let sent = card
            .save(&reckoned)
            .and_then(Setting::thresholds)
            .expect("three values");
        assert!((sent.enter_celsius - (208.0 - 32.0) * 5.0 / 9.0).abs() < 1e-9);
        assert!((sent.exit_below_kelvin - 5.0).abs() < 1e-9);
    }
}
