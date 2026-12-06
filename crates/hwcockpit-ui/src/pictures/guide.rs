// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The user guide's pictures (`docs/user-guide/images/`), drawn by the
//! window from its made-up service (decided on 2026-11-04) - a made-up
//! machine, so that no picture shows a real one.
//!
//! Each [`Picture`] is a shot of the window as `pictures.rs` draws its
//! shots, with what the guide's pictures need besides: the window speaking
//! English as a British Windows reports it (the guide names the window's
//! controls in English, `docs/user-guide/README.md`), light unless Windows
//! is dark: a page in a window of [`PAGE`], landscape, with what lies below
//! its foot cut (decided on 2026-12-05), or one part of a page (a card, a
//! dialog, an output's opened row), found in the screen reader's tree by its
//! role and name and cut out of a window grown until the page fits in it. The list names each picture as the
//! guide's files are named.
//!
//! Run by `scripts\guide-screenshots.ps1`, and by nothing else: the test is
//! ignored in an ordinary run, since its product is the files it writes.

use std::path::{Path, PathBuf};

use egui::{Pos2, Rect, Vec2, vec2};
use egui_kittest::TestRenderer;
use egui_kittest::wgpu::WgpuTestRenderer;
use image::RgbaImage;

use super::{BenchShot, DialogShot, Shot, drawn_in};
use crate::mock::Step;
use crate::mock::address::{
    Address, BatteryWord, CpuWord, DriverWord, ExternalWord, RightsWord, Scenario, WritingWord,
};
use crate::shell::{State, Window};
use crate::words::Words;

/// The display language of a British Windows.
const DISPLAY: &str = "en-GB";

/// The tallest a picture is grown to, so that a runaway page cannot fill a
/// disk.
const TALLEST: f32 = 6000.0;

/// The window a page's picture is taken in: landscape, and wide enough for
/// the processor's four groups of cores side by side. What lies below its
/// foot is not in the picture; a part the guide needs from there has a
/// picture of its own.
const PAGE: Vec2 = vec2(1600.0, 1000.0);

/// A moment of an evening's game, found with the made-up machine's own
/// signals (`gpu_load`, `gpu_heat` and `cpu_load`, `mock/signals.rs`): the
/// card's 3D engine over 75 % and its fan turning, the processor at about
/// half its load, both for twelve seconds on end, so that the picture taken
/// a few seconds after the window opens still shows it (`BUSY`).
const BUSY: &str = "2026-10-26T06:59:40Z";

/// How many seconds longer a page is left open for its second question:
/// the processor's page asks for its programs every five seconds
/// (`pages/processor.rs`).
const LATER: f64 = 5.5;

/// The output whose row is opened: the first on the page, the CPU fan.
const FIRST_OUTPUT: &str = "lpc/nct6779d/control/0";
const FIRST_OPENED: &str = "rules/outputs?open=lpc%2Fnct6779d%2Fcontrol%2F0";

/// `PC\Bediener`, an account the made-up Windows knows (`mock/accounts.rs`).
const OPERATOR: &str = "S-1-5-21-1000-2000-3000-1001";

/// One picture of the guide.
struct Picture {
    /// The shot: its name is the file's stem.
    shot: Shot,
    /// The window grown until the page fits in it, for the picture of a
    /// part, which is cut out of it wherever on the page the part stands. A
    /// page's picture is taken in a window of [`PAGE`] instead.
    grown: bool,
    /// The part of the window the picture is of, where it is not the whole.
    part: Option<Part>,
    /// The page left open [`LATER`] seconds longer, for what it asks again on
    /// its own clock: the programs using the processor most, which the
    /// made-up service, as the real one, says only at the second question.
    later: bool,
}

/// A part of the window, as the screen reader's tree places it.
#[derive(Clone, Copy)]
enum Part {
    /// A card of a page, by its heading: a region named by it.
    Card(fn(&dyn Words) -> &'static str),
    /// The dialog standing over the window.
    Dialog,
    /// The opened row of an output: its line and what opened under it.
    Opened,
}

/// A shot of the guide: the window as it opens on a page, light, in
/// English.
const fn of(name: &'static str, at: &'static str) -> Shot {
    Shot {
        display: DISPLAY,
        ..Shot::of(name, at, false)
    }
}

/// A shot of the guide with the made-up service's switches.
const fn with(name: &'static str, at: &'static str, address: Address) -> Shot {
    Shot {
        address,
        ..of(name, at)
    }
}

/// A page in a window of [`PAGE`].
const fn page(mut shot: Shot) -> Picture {
    shot.size = PAGE;
    Picture {
        shot,
        grown: false,
        part: None,
        later: false,
    }
}

/// A page in a window of [`PAGE`], left open [`LATER`] seconds longer.
const fn lingered(shot: Shot) -> Picture {
    Picture {
        later: true,
        ..page(shot)
    }
}

/// The window as it opens, at the shot's size.
const fn window(shot: Shot) -> Picture {
    Picture {
        shot,
        grown: false,
        part: None,
        later: false,
    }
}

/// A part of the window, the window grown until the page fits, so that the
/// part is in sight wherever it stands.
const fn part(shot: Shot, part: Part) -> Picture {
    Picture {
        shot,
        grown: true,
        part: Some(part),
        later: false,
    }
}

/// A taller window, for a part that lies below the first screen.
const TALL: Vec2 = vec2(1240.0, 1600.0);

const MANAGE: Address = Address {
    rights: RightsWord::Manage,
    ..Address::PLAIN
};

const I9: Address = Address {
    cpu: CpuWord::I9,
    ..Address::PLAIN
};

/// The pictures of the guide.
const PICTURES: &[Picture] = &[
    page(of("overview", "overview")),
    page(of("sensors", "sensors")),
    page(of("events", "events")),
    lingered(of("processor", "hardware/cpu")),
    page(of("graphics", "hardware/gpu/0")),
    page(of("memory", "hardware/memory")),
    page(of("drives", "hardware/drives")),
    page(of("network", "hardware/network")),
    page(with(
        "battery",
        "hardware/battery",
        Address {
            battery: BatteryWord::Notebook,
            ..Address::PLAIN
        },
    )),
    // The page opens with its first curve in the editor.
    page(of("profiles-and-curves", "rules/profiles-and-curves")),
    // The page with its signal path, down to the card's cooler that is only
    // read.
    page(of("outputs", "rules/outputs")),
    part(
        Shot {
            size: TALL,
            ..of("output-open", FIRST_OPENED)
        },
        Part::Opened,
    ),
    page(of("service", "system/service")),
    page(of("log", "system/logs")),
    page(of("settings", "settings")),
    page(of("info", "system/info")),
    // States and details the guide describes.
    page(with(
        "emergency",
        "overview",
        Address {
            scenario: Scenario::Emergency,
            ..Address::PLAIN
        },
    )),
    // Three and a half seconds after the made-up service went, as the
    // comparison's `offline-dark`.
    page(Shot {
        seconds: 7,
        after_ms: 600,
        ..with(
            "not-connected",
            "overview",
            Address {
                scenario: Scenario::Offline,
                ..Address::PLAIN
            },
        )
    }),
    page(with(
        "driver-missing",
        "overview",
        Address {
            driver: DriverWord::Missing,
            ..Address::PLAIN
        },
    )),
    page(with(
        "chip-unchecked",
        "rules/outputs",
        Address {
            writing: WritingWord::Unproven,
            ..Address::PLAIN
        },
    )),
    page(with(
        "ec-consent",
        "rules/outputs",
        Address {
            writing: WritingWord::Ec,
            ..Address::PLAIN
        },
    )),
    // "Calibrate" pressed in the first output's opened row.
    part(
        Shot {
            size: TALL,
            dialog: Some(DialogShot::Calibration(FIRST_OUTPUT, BenchShot::Form)),
            ..of("calibrate", FIRST_OPENED)
        },
        Part::Dialog,
    ),
    // "Own values" pressed on the emergency rule's card.
    part(
        Shot {
            size: TALL,
            own: true,
            ..with("emergency-rule", "settings", MANAGE)
        },
        Part::Card(|words| words.rule()),
    ),
    // An account the made-up Windows knows approved.
    part(
        Shot {
            size: TALL,
            steps: &[Step::Approve(OPERATOR)],
            ..with("approved-accounts", "settings", MANAGE)
        },
        Part::Card(|words| words.operators()),
    ),
    // The made-up program asks four seconds after the made-up service began
    // (`ASKS_AFTER_MS` in `mock/external.rs`), whatever page is open.
    part(
        Shot {
            seconds: 7,
            ..with(
                "program-asks",
                "overview",
                Address {
                    external: ExternalWord::Asks,
                    ..Address::PLAIN
                },
            )
        },
        Part::Dialog,
    ),
    part(
        Shot {
            size: TALL,
            ..of("hardware-report", "settings")
        },
        Part::Card(|words| words.report_section()),
    ),
    window(Shot {
        palette: Some(""),
        ..of("command-palette", "overview")
    }),
    window(Shot {
        strip: true,
        ..of("log-strip", "overview")
    }),
    // The pictures at the head of the root README, of the machine with the
    // sixteen-core Core i9 (`mock/cpu.rs`), so that the processor's rows
    // are many, two pixels per point, as a notebook's panel at 200 % draws
    // the window.
    window(Shot {
        size: vec2(1240.0, 900.0),
        instant: BUSY,
        scale: 2.0,
        ..with("readme-overview-light", "overview", I9)
    }),
    window(Shot {
        size: vec2(1240.0, 900.0),
        instant: BUSY,
        scale: 2.0,
        dark: true,
        ..with("readme-overview-dark", "overview", I9)
    }),
    // The four of "A look inside": each a page in a window of `PAGE`, as the
    // guide's are.
    lingered(Shot {
        instant: BUSY,
        ..with("readme-processor", "hardware/cpu", I9)
    }),
    page(Shot {
        instant: BUSY,
        ..with("readme-graphics", "hardware/gpu/0", I9)
    }),
    page(Shot {
        instant: BUSY,
        ..with("readme-fan-control", "rules/profiles-and-curves", I9)
    }),
    page(Shot {
        instant: BUSY,
        ..with("readme-outputs", "rules/outputs", I9)
    }),
];

/// Where the pictures go.
fn folder() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/user-guide/images")
}

/// One more pass of the window on its state, `height` points high.
fn pass(
    ctx: &egui::Context,
    shot: &Shot,
    model: &crate::model::Model,
    state: &mut State,
    height: f32,
    later: f64,
) -> egui::FullOutput {
    let mut input = shot.input(later);
    input.screen_rect = Some(Rect::from_min_size(Pos2::ZERO, vec2(shot.size.x, height)));
    ctx.run_ui(input, |ui| {
        crate::app::content(ui, model, state, Window::default());
    })
}

/// What the page asked [`LATER`] seconds on: its second question for the
/// programs answered as the made-up service answers a second question so
/// soon after the first (`MadeUp::busy_programs`), every other question as
/// at the shot's moment.
fn answer_again(shot: &Shot, state: &mut State, words: &dyn Words) {
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "a few seconds in milliseconds"
    )]
    let asked_at = crate::mock::instant_ms(shot.instant).unwrap_or_default()
        + shot.seconds * 1000
        + shot.after_ms
        + (LATER * 1000.0) as u64;
    for request in state.take_requests() {
        let answer = if request.method == "processor.programs" {
            let limit = request.params["limit"]
                .as_u64()
                .and_then(|limit| u32::try_from(limit).ok())
                .unwrap_or(10);
            Ok(crate::mock::programs::busiest_at(asked_at, limit))
        } else {
            crate::mock::answer_after(
                shot.instant,
                shot.seconds,
                shot.after_ms,
                shot.address,
                words,
                shot.steps,
                request.method,
                request.params,
            )
            .map_err(crate::bridge::Failure::refused)
        };
        state.answered(request.reply, &answer);
    }
}

/// Draws one picture of the guide.
fn draw(renderer: &mut WgpuTestRenderer, picture: &Picture) -> Result<RgbaImage, String> {
    let shot = &picture.shot;
    let name = shot.name;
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
    let ctx = egui::Context::default();
    if picture.part.is_some() {
        ctx.enable_accesskit();
    }
    let (mut output, mut state) = drawn_in(&model, shot, &ctx, |output| {
        renderer.handle_delta(&mut output.textures_delta);
    });
    let later = if picture.later { LATER } else { 0.0 };
    if picture.later {
        for _ in 0..3 {
            output = pass(&ctx, shot, &model, &mut state, shot.size.y, later);
            renderer.handle_delta(&mut output.textures_delta);
            answer_again(shot, &mut state, &*speech);
        }
    }
    if picture.grown {
        // Taller by what the page's scrolling box holds beyond its height,
        // and measured again, since a taller window can lay a page out anew.
        // How far `main` scrolls is what the frame holds a scroll "to the
        // foot" to.
        let mut height = shot.size.y;
        for _ in 0..4 {
            state.scroll.1 = f32::MAX;
            for _ in 0..2 {
                let mut each = pass(&ctx, shot, &model, &mut state, height, later);
                renderer.handle_delta(&mut each.textures_delta);
            }
            let beyond = state.scroll.1;
            if beyond <= 0.0 || height >= TALLEST {
                break;
            }
            height = (height + beyond).min(TALLEST);
        }
        state.scroll.1 = 0.0;
        for _ in 0..2 {
            output = pass(&ctx, shot, &model, &mut state, height, later);
            renderer.handle_delta(&mut output.textures_delta);
        }
    }
    let cut = match picture.part {
        Some(part) => {
            crate::shell::access::steer(&ctx, &mut output.platform_output);
            let update = output
                .platform_output
                .accesskit_update
                .take()
                .ok_or_else(|| format!("{name}: no tree"))?;
            Some(found(&update, part, &*speech).ok_or_else(|| format!("{name}: no such part"))?)
        }
        None => None,
    };
    let whole = renderer.render(&ctx, &output)?;
    let Some(cut) = cut else {
        return Ok(whole);
    };
    // In pixels, out to the whole pixels the part touches.
    let scale = ctx.pixels_per_point();
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "a part of a picture a few thousand pixels large"
    )]
    let [left, top, right, bottom] = [
        (cut.min.x * scale).floor().max(0.0) as u32,
        (cut.min.y * scale).floor().max(0.0) as u32,
        ((cut.max.x * scale).ceil() as u32).min(whole.width()),
        ((cut.max.y * scale).ceil() as u32).min(whole.height()),
    ];
    if right <= left || bottom <= top {
        return Err(format!("{name}: the part is empty"));
    }
    Ok(image::imageops::crop_imm(&whole, left, top, right - left, bottom - top).to_image())
}

/// Where the part stands in the window, in points.
fn found(update: &egui::accesskit::TreeUpdate, part: Part, words: &dyn Words) -> Option<Rect> {
    use egui::accesskit::Role;
    use egui_kittest::kittest::{AccessKitNode, State};

    fn walk<'tree>(node: &AccessKitNode<'tree>, into: &mut Vec<AccessKitNode<'tree>>) {
        for child in node.children() {
            if child.is_hidden() {
                continue;
            }
            into.push(child);
            walk(&child, into);
        }
    }

    let tree = State::new(update.clone());
    let mut all = Vec::new();
    walk(&tree.root(), &mut all);
    let rect = |node: &AccessKitNode<'_>| {
        node.bounding_box().map(|rect| {
            #[expect(
                clippy::cast_possible_truncation,
                reason = "a place in a window a few thousand points large"
            )]
            let rect = Rect::from_min_max(
                egui::pos2(rect.x0 as f32, rect.y0 as f32),
                egui::pos2(rect.x1 as f32, rect.y1 as f32),
            );
            rect
        })
    };
    match part {
        Part::Card(heading) => {
            let heading = heading(words);
            all.iter()
                .find(|node| {
                    node.role() == Role::Region && node.label().as_deref() == Some(heading)
                })
                .and_then(rect)
        }
        // The dialog is told over the whole window, its layer; its frame is
        // the ground under its content, the largest box inside it
        // (`dialogs/shell.rs`, `open`).
        Part::Dialog => {
            let dialog = all
                .iter()
                .find(|node| matches!(node.role(), Role::Dialog | Role::AlertDialog))?;
            let layer = rect(dialog)?;
            dialog
                .children()
                .filter_map(|child| rect(&child))
                .filter(|inside| *inside != layer && layer.contains_rect(*inside))
                .max_by(|one, other| one.area().total_cmp(&other.area()))
        }
        // The row's button, opened, and the region of what opened right
        // under it.
        Part::Opened => all
            .iter()
            .filter(|node| node.role() == Role::Button && node.data().is_expanded() == Some(true))
            .filter_map(rect)
            .find_map(|line| {
                all.iter()
                    .filter(|node| node.role() == Role::Region)
                    .filter_map(rect)
                    .find(|body| {
                        (body.min.y - line.max.y).abs() < 1.0
                            && (body.min.x - line.min.x).abs() < 1.0
                    })
                    .map(|body| line.union(body))
            }),
    }
}

/// Draws the guide's pictures and writes them over the ones there.
/// `HWCOCKPIT_SHOTS` keeps those whose name holds it, as `--grep` did.
#[test]
#[ignore = "writes the user guide's pictures; run by scripts\\guide-screenshots.ps1"]
#[expect(clippy::print_stdout, reason = "the pictures written, one line each")]
fn pictures_of_the_user_guide() {
    let only = std::env::var("HWCOCKPIT_SHOTS").ok();
    let pictures: Vec<&Picture> = PICTURES
        .iter()
        .filter(|picture| {
            only.as_deref()
                .is_none_or(|only| picture.shot.name.contains(only))
        })
        .collect();
    assert!(!pictures.is_empty(), "no picture is named so");
    std::fs::create_dir_all(folder()).expect("the folder is made");
    let chunk = pictures.len().div_ceil(4).max(1);
    let written: Vec<Result<String, String>> = std::thread::scope(|scope| {
        let running: Vec<_> = pictures
            .chunks(chunk)
            .map(|part| {
                scope.spawn(move || {
                    let mut renderer = WgpuTestRenderer::new();
                    part.iter()
                        .map(|picture| {
                            let name = picture.shot.name;
                            let drawn = draw(&mut renderer, picture)?;
                            let bytes = super::kept::encoded(&drawn)?;
                            std::fs::write(folder().join(format!("{name}.png")), &bytes)
                                .map_err(|error| format!("{name}: {error}"))?;
                            Ok(format!(
                                "{name:<26} {:>5} x {:<5} {:>8} bytes",
                                drawn.width(),
                                drawn.height(),
                                bytes.len()
                            ))
                        })
                        .collect::<Vec<_>>()
                })
            })
            .collect();
        running
            .into_iter()
            .flat_map(|thread| thread.join().expect("the pictures are drawn"))
            .collect()
    });
    for line in written.iter().flatten() {
        println!("{line}");
    }
    let failed: Vec<&String> = written
        .iter()
        .filter_map(|each| each.as_ref().err())
        .collect();
    assert!(failed.is_empty(), "{failed:#?}");
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every picture has a name of its own, and the pictures are the ones
    /// the guide shows: a file each in `docs/user-guide/images/`, and no
    /// file there without a picture.
    #[test]
    fn the_pictures_are_the_guide_s() {
        let mut names: Vec<String> = PICTURES
            .iter()
            .map(|picture| format!("{}.png", picture.shot.name))
            .collect();
        names.sort_unstable();
        let count = names.len();
        names.dedup();
        assert_eq!(names.len(), count, "a name twice");
        let mut files: Vec<String> = std::fs::read_dir(folder())
            .expect("the guide's pictures")
            .filter_map(|entry| entry.ok()?.file_name().into_string().ok())
            .collect();
        files.sort_unstable();
        assert_eq!(files, names);
    }
}
