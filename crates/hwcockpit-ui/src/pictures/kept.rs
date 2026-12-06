// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The window's own pictures, kept in the repository (decided on
//! 2026-11-04): what the window drew when a picture was last accepted is
//! what a change is held against.
//!
//! [`KEPT`] names the shots of [`SHOTS`] that are kept - one of each page and
//! of each state of the frame that matters, both themes of every page - and
//! `crates/hwcockpit-ui/pictures/` holds one PNG of each, under the shot's
//! name. The test draws every one of them from the made-up service as
//! `pictures.rs` draws it (`render_with`), and fails on a picture with a
//! pixel that differs from the one kept by more than [`CHANGE`] in a channel,
//! as egui_kittest's snapshots fail; it leaves what it drew and where it
//! differs in `target/pictures/kept/` (`<name>.new.png`, `<name>.diff.png`).
//!
//! A picture that is meant to change is accepted with `UPDATE_SNAPSHOTS=1`,
//! the variable egui_kittest reads for the same: the test then writes what
//! it drew over every kept picture that differs, and adds the missing ones.
//! Look at each before committing it.
//!
//! It draws with wgpu on the adapter egui_kittest prefers, the processor's own
//! (WARP on Windows), so it needs no graphics card and runs in
//! `scripts\test.ps1`. The pictures say days and times of day: every shot is
//! drawn with the zone pinned to UTC+2 (`words::locale::pin_zone`), so the test
//! compares the same pictures on a machine in any zone. Until 2026-11-11 a
//! machine in another zone compared nothing and passed.

use std::path::{Path, PathBuf};

use egui_kittest::wgpu::WgpuTestRenderer;
use image::RgbaImage;

use super::{SHOTS, Shot, apart_by, render_with};

/// The shots whose pictures are kept. Every page as it opens, dark and
/// light, and the curve editor on an empty profile; the frame's states - English, narrow, at the least size, folded,
/// the start screen, the connection lost, the emergency, the strip, the
/// palette, the light's list, the configuration sealed, every output handed
/// to the BIOS with its receipt, the contrast theme dark and light -; the
/// overview with outputs
/// in trouble in the three scenarios that have them (ADR-0241); the
/// overview with the notebook's battery in its band, dark and light
/// (ADR-0276); the overview's hour alone; and one of each of the frame's
/// dialogs.
pub(super) const KEPT: &[&str] = &[
    // The frame and its states.
    "overview-dark",
    "overview-light",
    "overview-dark-en",
    "narrow-dark",
    "least-dark",
    "folded-dark",
    "start-dark",
    "offline-dark",
    "emergency-dark",
    "strip-dark",
    "palette-dark",
    "messages-dark",
    "sealed-dark",
    "released-dark",
    "forced-overview-dark",
    "forced-overview-light",
    "charts-dark",
    // The outputs in trouble on the overview's band (ADR-0241): one blind
    // and one written by another program, one given up on with its high
    // alarm, and every output handed back for want of the rule's reading.
    "overview-limited-dark",
    "overview-undriveable-dark",
    "overview-source-lost-dark",
    // The battery as the band's second part (ADR-0276), dark and light.
    "overview-battery-dark",
    "overview-battery-light",
    // Every page, dark and light.
    "sensors-dark",
    "sensors-light",
    "events-dark",
    "events-light",
    "processor-dark",
    "processor-light",
    "processor-particulars-dark",
    "processor-particulars-amd-light",
    "graphics-dark",
    "graphics-light",
    "memory-dark",
    "memory-light",
    "drives-dark",
    "drives-light",
    "network-dark",
    "wireless-dark",
    "wireless-picked-light",
    "network-light",
    "battery-page-dark",
    "battery-page-light",
    "curves-dark",
    "curves-light",
    // The curve editor on an empty profile: its offers as cards and the
    // outputs beside them.
    "curves-empty-dark",
    "curves-empty-light",
    "control-dark",
    "control-light",
    "service-dark",
    "service-light",
    "logs-dark",
    "logs-light",
    "settings-dark",
    "settings-light",
    "info-dark",
    "info-light",
    "setup-notice-dark",
    "setup-notice-light",
    "setup-hardware-dark",
    "setup-hardware-light",
    // The dialogs.
    "stop-dark",
    "calibrate-dark",
    "proof-dark",
    "backups-dark",
    "import-dark",
    "profile-new-dark",
    "curve-copy-dark",
    "delete-curve-dark",
    "close-question-dark",
    "program-dark",
];

/// How far a channel may part, out of 255, before a pixel counts as
/// changed: what one adapter's rounding moves a blended edge by, and less
/// than the step between two of the window's colours. No pixel may change
/// by more, as egui_kittest's snapshots allow none by default.
const CHANGE: u8 = 3;

/// The variable that accepts what was drawn, egui_kittest's name for it.
const UPDATE: &str = "UPDATE_SNAPSHOTS";

/// How many shots are drawn at once, each thread with a renderer of its own.
const AT_ONCE: usize = 6;

/// Where the kept pictures are: tests' data of this crate, beside its
/// sources.
pub(super) fn folder() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("pictures")
}

/// Where a picture that differs is left, with where it differs.
fn left() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/pictures/kept")
}

/// Whether what is drawn is accepted: `UPDATE_SNAPSHOTS` set to anything
/// but a no, as egui_kittest reads it.
fn accepting() -> bool {
    std::env::var(UPDATE)
        .is_ok_and(|value| !matches!(value.as_str(), "" | "0" | "false" | "no" | "off"))
}

/// A picture as a PNG, packed as tightly as the encoder packs: the kept
/// pictures and the user guide's are in the repository.
pub(super) fn encoded(picture: &RgbaImage) -> Result<Vec<u8>, String> {
    use image::ImageEncoder;
    use image::codecs::png::{CompressionType, FilterType, PngEncoder};

    let mut bytes = Vec::new();
    PngEncoder::new_with_quality(&mut bytes, CompressionType::Best, FilterType::Adaptive)
        .write_image(
            picture.as_raw(),
            picture.width(),
            picture.height(),
            image::ExtendedColorType::Rgba8,
        )
        .map_err(|error| error.to_string())?;
    Ok(bytes)
}

/// The zone the pictures are pinned to: two hours ahead of UTC, in
/// milliseconds.
const ZONE_MS: i64 = 2 * 3_600_000;

/// When an offset of two hours held summer time in 2026, in milliseconds
/// since 1970: from 01:00 UTC on 29 March to 01:00 UTC on 25 October. The
/// pin is a fixed offset, so a shot must be taken within it.
const SUMMER_2026: std::ops::Range<u64> = 1_774_746_000_000..1_792_890_000_000;

/// What came of one kept shot.
enum Kept {
    /// Drawn as it is kept.
    Same,
    /// Drawn otherwise, or kept nowhere, and written as accepted.
    Accepted,
}

/// Draws one kept shot and holds it against its picture.
fn hold(renderer: &mut WgpuTestRenderer, shot: &Shot, accept: bool) -> Result<Kept, String> {
    let name = shot.name;
    // The model and the frame both read moments, on this thread.
    let _zone = crate::words::locale::pin_zone(ZONE_MS);
    let speech = shot.speech();
    let model = crate::mock::model_after(
        shot.instant,
        shot.seconds,
        shot.after_ms,
        shot.address,
        &*speech,
        shot.steps,
    )
    .ok_or_else(|| format!("{name}: the made-up service did not answer"))?;
    let (drawn, _) = render_with(renderer, &model, shot)?;
    let file = folder().join(format!("{name}.png"));
    let write = |path: &Path, picture: &RgbaImage| {
        encoded(picture)
            .and_then(|bytes| std::fs::write(path, bytes).map_err(|error| error.to_string()))
            .map_err(|error| format!("{name}: {} not written: {error}", path.display()))
    };
    let (differs, apart) = match image::open(&file) {
        Ok(kept) => {
            let kept = kept.to_rgba8();
            match apart_by(&kept, &drawn, CHANGE) {
                Some((0, _)) => return Ok(Kept::Same),
                Some((count, picture)) => (format!("{count} pixels changed"), Some(picture)),
                None => (
                    format!(
                        "drawn {:?}, kept {:?}",
                        drawn.dimensions(),
                        kept.dimensions()
                    ),
                    None,
                ),
            }
        }
        Err(_) => ("no picture kept".to_owned(), None),
    };
    if accept {
        write(&file, &drawn)?;
        return Ok(Kept::Accepted);
    }
    std::fs::create_dir_all(left()).map_err(|error| format!("{name}: {error}"))?;
    let new = left().join(format!("{name}.new.png"));
    write(&new, &drawn)?;
    if let Some(picture) = apart {
        write(&left().join(format!("{name}.diff.png")), &picture)?;
    }
    Err(format!(
        "{name}: {differs}; drawn in {}, accepted with {UPDATE}=1",
        new.display()
    ))
}

/// Every kept shot drawn as it is kept (see the module).
#[test]
#[expect(clippy::print_stderr, reason = "says what it accepted")]
fn the_window_draws_its_kept_pictures() {
    let accept = accepting();
    let shots: Vec<&Shot> = KEPT
        .iter()
        .filter_map(|name| SHOTS.iter().find(|shot| shot.name == *name))
        .collect();
    assert_eq!(shots.len(), KEPT.len(), "every kept shot is listed");
    let chunk = shots.len().div_ceil(AT_ONCE).max(1);
    let outcomes: Vec<Result<Kept, String>> = std::thread::scope(|scope| {
        let running: Vec<_> = shots
            .chunks(chunk)
            .map(|part| {
                scope.spawn(move || {
                    let mut renderer = WgpuTestRenderer::new();
                    part.iter()
                        .map(|shot| hold(&mut renderer, shot, accept))
                        .collect::<Vec<_>>()
                })
            })
            .collect();
        running
            .into_iter()
            .flat_map(|thread| thread.join().expect("the shots are drawn"))
            .collect()
    });
    let accepted = outcomes
        .iter()
        .filter(|outcome| matches!(outcome, Ok(Kept::Accepted)))
        .count();
    if accepted > 0 {
        eprintln!("{accepted} pictures accepted into {}", folder().display());
    }
    let failed: Vec<&String> = outcomes
        .iter()
        .filter_map(|outcome| outcome.as_ref().err())
        .collect();
    assert!(
        failed.is_empty(),
        "{} of {}: {failed:#?}",
        failed.len(),
        KEPT.len()
    );
}

/// Every kept shot is taken in the summer time its zone is pinned to, and
/// the pin reads a moment two hours ahead of UTC - the shots' moment, 07:06
/// UTC on 12 October 2026, as 09:06.
#[test]
fn every_kept_shot_is_drawn_in_the_zone_it_was_kept_in() {
    for name in KEPT {
        let shot = SHOTS
            .iter()
            .find(|shot| shot.name == *name)
            .unwrap_or_else(|| panic!("{name} is no shot"));
        let at = crate::mock::instant_ms(shot.instant)
            .unwrap_or_else(|| panic!("{name}: {} is no instant", shot.instant));
        assert!(SUMMER_2026.contains(&at), "{name}: {}", shot.instant);
    }
    let _zone = crate::words::locale::pin_zone(ZONE_MS);
    let moment = crate::words::locale::local_moment(1_791_788_760_000).expect("a moment");
    assert_eq!(
        (
            moment.year,
            moment.month,
            moment.day,
            moment.hour,
            moment.minute
        ),
        (2026, 10, 12, 9, 6)
    );
}

/// The kept shots are listed once each, every one of them is a shot of the
/// comparison, and the folder holds a picture of each and nothing else.
#[test]
fn the_kept_pictures_are_the_kept_shots() {
    let mut names: Vec<&str> = KEPT.to_vec();
    names.sort_unstable();
    names.dedup();
    assert_eq!(names.len(), KEPT.len(), "a shot kept twice");
    for name in KEPT {
        assert!(
            SHOTS.iter().any(|shot| shot.name == *name),
            "{name} is no shot"
        );
    }
    let mut files: Vec<String> = std::fs::read_dir(folder())
        .expect("the folder of the kept pictures")
        .filter_map(|entry| entry.ok()?.file_name().into_string().ok())
        .collect();
    files.sort_unstable();
    let mut wanted: Vec<String> = KEPT.iter().map(|name| format!("{name}.png")).collect();
    wanted.sort_unstable();
    assert_eq!(files, wanted);
}
