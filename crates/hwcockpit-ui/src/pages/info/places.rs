// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Where the files lie: the card "Dateien" of the info page (ADR-0095).
//!
//! Paths as text, each with the button that copies it, and nothing that
//! opens Explorer - the sentence under the rows says why. **Two kinds of
//! place**, kept apart: files on this machine, and the documentation, which
//! lies in the repository on GitHub - its address a link that opens it in
//! the browser, with a button that copies it, and a sentence that says so
//! (ADR-0297). The configuration's and the window's paths are decided by
//! the data model (ADR-0008) and written with their variables unexpanded, as
//! Explorer takes them from the clipboard; the log folder is the one path the
//! service names, and stands only where it has named one (ADR-0026).
//!
//! Measured on 2026-11-01: the rows 10 under the
//! head, 55.22 high and the last 47.22; each sentence 10 under its rows, the
//! documentation's row 10 under the first.

#![expect(
    clippy::indexing_slicing,
    reason = "indexes from before the lint; replaced by `get` and iterators when this file is next worked on"
)]
use egui::{Id, Ui};

use super::link::{PathValue, sentence};
use crate::components::copy_text;
use crate::components::field;
use crate::look::{Palette, SPACE};
use crate::shell::State;
use crate::words::Words;

/// Where the configuration and the window's preferences lie (ADR-0008,
/// `data-model.md`, sections 7 and 9), as the data model writes them.
pub(crate) const CONFIG_FILE: &str = r"%ProgramData%\HardwareCockpit\config.json";
pub(crate) const UI_FILE: &str = r"%AppData%\HardwareCockpit\ui.json";

/// Where the documentation starts: its first page in the repository on
/// GitHub (ADR-0296), opened in the browser on a press (ADR-0297).
pub(crate) const DOCS_ADDRESS: &str = "https://github.com/AZ9W/hwcockpit/blob/main/docs/README.md";

/// The address as the row shows it: the repository, which a reader
/// recognises, rather than the whole of the link the button copies.
pub(crate) const DOCS_SHOWN: &str = "github.com/AZ9W/hwcockpit";

/// Draws the card's body from `left` and `top` inside its edge, `width`
/// wide, the log folder where the service named one; says where it ends.
#[expect(
    clippy::too_many_arguments,
    reason = "the card's place, the folder and the frame's state"
)]
pub(super) fn body(
    ui: &Ui,
    id: Id,
    left: f32,
    top: f32,
    width: f32,
    log_folder: Option<&str>,
    palette: &Palette,
    state: &mut State,
) -> f32 {
    let speech = state.speech;
    let words: &dyn Words = &*speech;
    let x = left + SPACE[6];
    let inner = width - 2.0 * SPACE[6];
    let mut y = top + SPACE[4];
    let mut copied: Option<String> = None;

    // The files on this machine.
    let mut paths: Vec<(&str, String)> = vec![(words.info_config_file(), CONFIG_FILE.to_owned())];
    if let Some(folder) = log_folder {
        paths.push((words.info_log_folder(), folder.to_owned()));
    }
    paths.push((words.info_ui_file(), UI_FILE.to_owned()));
    let (_, wide) = field::columns(inner, paths.len());
    let values: Vec<PathValue> = paths
        .iter()
        .map(|(_, path)| PathValue::new(ui, path, None, words, palette))
        .collect();
    let heights: Vec<f32> = values.iter().map(|value| value.height(wide)).collect();
    let laid = field::lay(x, y, inner, &heights);
    let labels: Vec<&str> = paths.iter().map(|(label, _)| *label).collect();
    field::paint(ui, &laid, &labels, palette);
    for (at, (value, (_, path))) in values.iter().zip(&paths).enumerate() {
        if value.show(
            ui,
            id.with(("path", at)),
            laid.values[at],
            laid.wide,
            palette,
            state,
        ) {
            copied = Some(path.clone());
        }
    }
    y += laid.height + SPACE[4];
    y = sentence(ui, words.info_places_why(), x, y, inner, palette) + SPACE[4];

    // The documentation, which is not a file of this machine.
    let docs = PathValue::address(ui, DOCS_SHOWN, DOCS_ADDRESS, words, palette);
    let laid = field::lay(x, y, inner, &[docs.height(inner)]);
    field::paint(ui, &laid, &[words.info_docs()], palette);
    if docs.show(
        ui,
        id.with("docs"),
        laid.values[0],
        laid.wide,
        palette,
        state,
    ) {
        copied = Some(DOCS_ADDRESS.to_owned());
    }
    y += laid.height + SPACE[4];
    y = sentence(ui, words.info_docs_online(), x, y, inner, palette);
    if let Some(path) = copied {
        copy_text::copy(ui, state, path);
    }
    y + SPACE[5]
}
