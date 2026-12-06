// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! An output's name and role, changed where the output is shown.
//!
//! Opened by "Name und Rolle" in an opened row, and only while it is open: the
//! fields start from what is stored each time ([`Draft::of`]). The name field
//! takes the keyboard as it opens; Escape in either field and "Abbrechen" close
//! it; Enter and "Speichern" store, and the form stays open with the reason
//! where that did not go through. No question after it - a name and the roles
//! offered here change nothing the service does. The pump role is shown and
//! held, never given nor taken here. The role "CPU" taken off an output nobody
//! decided about is stored with "may not stand still" beside the new role
//! (`crate::presets::give_role`, ADR-0271), and the form says under the role,
//! while it is chosen away, that the fan keeps turning until "Darf stillstehen
//! (0 %)" is ticked ([`Draft::keeps_turning`]).

use egui::{Id, Rect, Ui, pos2, vec2};
use hwcockpit_config::{ControlConfig, FanRole};
use hwcockpit_ipc::ControlInfo;

use super::calibrate::mark;
use crate::components::minor::Minor;
use crate::components::select::{self, Select};
use crate::components::text_field;
use crate::look::{self, Palette, size};
use crate::presets::role_word;
use crate::shell::State;
use crate::shell::text::{Face, Text, line_height, wrapped};
use crate::words::Words;

/// The roles the form offers: every one but the pump (`offered`).
const OFFERED: [FanRole; 3] = [FanRole::Cpu, FanRole::Case, FanRole::Radiator];

/// The form's draft, kept while it is open.
#[derive(Debug, Clone, PartialEq)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "each is one fact of the form, kept apart"
)]
pub(crate) struct Draft {
    /// The output it is of.
    pub(crate) control: String,
    pub(crate) name: String,
    pub(crate) role: Option<FanRole>,
    /// Whether the output is stored as a pump, whose role is held.
    pub(crate) pump: bool,
    /// Whether it is stored with the role "CPU" and a standstill nobody
    /// decided, which its role alone keeps turning (ADR-0225;
    /// `crate::presets::cpu_taken_off`).
    processor_undecided: bool,
    /// Whether the save is on its way.
    pub(crate) saving: bool,
    /// Why the last save did not go through.
    pub(crate) problem: Option<String>,
    /// Whether the name field has taken the keyboard once.
    focused: bool,
}

impl Draft {
    /// The fields from what is stored - `entry`, the output's: the given
    /// name, or empty where nobody gave one, and the role.
    pub(crate) fn of(control: &ControlInfo, name: &str, entry: Option<&ControlConfig>) -> Self {
        let role = entry.and_then(|entry| entry.role);
        Self {
            control: control.id.clone(),
            name: if name == control.name {
                String::new()
            } else {
                name.to_owned()
            },
            role,
            pump: role == Some(FanRole::Pump),
            processor_undecided: crate::presets::cpu_taken_off(entry, None),
            saving: false,
            problem: None,
            focused: false,
        }
    }

    /// Whether the role chosen takes the role "CPU" off an output whose
    /// standstill nobody decided: stored, its fan keeps turning, and the form
    /// says so under the role (ADR-0271).
    pub(crate) fn keeps_turning(&self) -> bool {
        self.processor_undecided && self.role != Some(FanRole::Cpu)
    }
}

/// What came of a frame of the form.
#[derive(Debug, Clone, PartialEq)]
pub(super) enum Asked {
    /// Store the name and the role; a pump hands its own back.
    Save(String, Option<FanRole>),
    Close,
}

/// The field's width (18 em at `size::TEXT`) and height (at least
/// `TARGET`).
const FIELD_WIDTH: f32 = 18.0 * size::TEXT;

/// Draws the form from `at` across `width`; says how tall it came out and
/// what was asked.
#[expect(
    clippy::too_many_lines,
    reason = "the form's fields in the order they stand"
)]
#[expect(
    clippy::too_many_arguments,
    reason = "the form, its place and the frame's state"
)]
pub(super) fn show(
    ui: &Ui,
    id: Id,
    at: egui::Pos2,
    width: f32,
    control: &ControlInfo,
    draft: &mut Draft,
    palette: &Palette,
    words: &dyn Words,
    state: &mut State,
) -> (f32, Option<Asked>) {
    let painter = ui.painter().clone();
    let label_line = line_height(size::SMALL);
    let label = |said: &str| {
        Text::new(
            &painter,
            &said.to_uppercase(),
            Face::Semibold,
            size::SMALL,
            0.08 * size::SMALL,
            palette.ink_faint,
        )
    };
    let field_height = look::TARGET.max(line_height(size::TEXT) + 2.0 * (3.0 + 1.0));
    let top = at.y + look::SPACE[1];
    let mut asked = None;
    // The fields, their labels over them, the buttons at their foot.
    let labels_top = top;
    let field_top = labels_top + label_line + look::SPACE[0];
    let mut x = at.x;
    label(words.name_label()).paint_in_line(&painter, pos2(x, labels_top), label_line);
    let field_id = id.with("name");
    if !draft.focused {
        draft.focused = true;
        ui.memory_mut(|memory| memory.request_focus(field_id));
    }
    let typed = text_field::show(
        ui,
        field_id,
        Rect::from_min_size(
            pos2(x, field_top),
            vec2(FIELD_WIDTH.min(width), field_height),
        ),
        &mut draft.name,
        hwcockpit_config::MAX_NAME,
        Some(&control.name),
        palette,
        &mut state.focus,
    );
    // Named by its label, not by the
    // capitals it is painted in.
    crate::shell::access::named(ui, field_id, words.name_label());
    if typed.escaped {
        asked = Some(Asked::Close);
    } else if typed.entered && !draft.saving {
        asked = Some(Asked::Save(
            draft.name.clone(),
            if draft.pump {
                Some(FanRole::Pump)
            } else {
                draft.role
            },
        ));
    }
    x += FIELD_WIDTH.min(width) + look::SPACE[4];
    // A role only for an output this build may drive.
    if control.writable {
        label(words.role_label()).paint_in_line(&painter, pos2(x, labels_top), label_line);
        let names: Vec<String> = if draft.pump {
            vec![words.role_name("pump").to_owned()]
        } else {
            std::iter::once(words.role_none().to_owned())
                .chain(
                    OFFERED
                        .iter()
                        .map(|role| words.role_name(role_word(*role)).to_owned()),
                )
                .collect()
        };
        let chosen = if draft.pump {
            0
        } else {
            draft
                .role
                .and_then(|role| OFFERED.iter().position(|each| *each == role))
                .map_or(0, |at| at + 1)
        };
        let wide = select::width(&painter, &names, width);
        if let Some(picked) = select::show_kept(
            ui,
            id.with("role"),
            Rect::from_min_size(pos2(x, field_top), vec2(wide, field_height)),
            &Select {
                names: &names,
                chosen,
                enabled: !draft.saving && !draft.pump,
                groups: &[],
            },
            palette,
            &mut state.focus,
        ) {
            draft.role = picked
                .checked_sub(1)
                .and_then(|at| OFFERED.get(at).copied());
        }
        // Named by its label, as the name field.
        crate::shell::access::named(ui, id.with("role"), words.role_label());
        x += wide + look::SPACE[4];
        mark(
            ui,
            id.with("pump"),
            pos2(x, field_top + (field_height - Minor::height()) / 2.0),
            (
                if draft.pump {
                    words.role_pump_kept()
                } else {
                    words.role_pump_in_setup()
                },
                words.role(),
            ),
            palette,
            state,
        );
        x += crate::components::explain::glyph(size::BODY) + look::SPACE[4];
    }
    // The two buttons, at the foot of the fields.
    let button_top = field_top + field_height - Minor::height();
    let save = Minor::new(&painter, words.control_identity_save(), palette);
    if save.show(
        ui,
        id.with("save"),
        pos2(x, button_top),
        !draft.saving,
        palette,
        state,
    ) {
        asked = Some(Asked::Save(
            draft.name.clone(),
            if draft.pump {
                Some(FanRole::Pump)
            } else {
                draft.role
            },
        ));
    }
    x += save.width() + look::SPACE[2];
    let cancel = Minor::new(&painter, words.cancel(), palette);
    if cancel.show(
        ui,
        id.with("cancel"),
        pos2(x, button_top),
        true,
        palette,
        state,
    ) {
        asked = Some(Asked::Close);
    }
    let mut y = field_top + field_height + look::SPACE[1];
    let caps = line_height(size::CAPS);
    for text in wrapped(
        &painter,
        words.control_name_empty(),
        Face::Body,
        size::CAPS,
        palette.ink_faint,
        width,
        0.0,
    ) {
        text.paint_in_line(&painter, pos2(at.x, y), caps);
        y += caps;
    }
    // Under the role, while the role "CPU" is chosen away from an output nobody
    // decided about: its fan keeps turning (ADR-0271). Said to a screen reader
    // as it appears.
    if control.writable && draft.keeps_turning() {
        y += look::SPACE[1];
        let top = y;
        let hint = words.role_cpu_keeps_turning();
        let note = line_height(size::NOTE);
        for text in wrapped(
            &painter,
            hint,
            Face::Body,
            size::NOTE,
            palette.ink_dim,
            width,
            0.0,
        ) {
            text.paint_in_line(&painter, pos2(at.x, y), note);
            y += note;
        }
        crate::shell::access::region(
            ui,
            id.with("keeps turning"),
            Rect::from_min_max(pos2(at.x, top), pos2(at.x + width, y)),
            crate::shell::access::Tone::Status,
            hint,
        );
    }
    if let Some(problem) = &draft.problem {
        y += look::SPACE[1];
        let note = line_height(size::NOTE);
        // The problem is an alert.
        crate::shell::access::region(
            ui,
            Id::NULL.with(("naming problem", at.x.to_bits())),
            Rect::from_min_size(pos2(at.x, y), vec2(width, 3.0 * note)),
            crate::shell::access::Tone::Alert,
            problem,
        );
        for text in wrapped(
            &painter,
            problem,
            Face::Body,
            size::NOTE,
            palette.bad,
            width,
            0.0,
        ) {
            text.paint_in_line(&painter, pos2(at.x, y), note);
            y += note;
        }
    }
    (y - at.y, asked)
}
