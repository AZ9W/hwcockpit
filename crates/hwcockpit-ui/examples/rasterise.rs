// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Draws an SVG as square PNGs, for `scripts/build-icons.ps1`:
//!
//! ```text
//! cargo run -p hwcockpit-ui --example rasterise -- <drawing.svg> <folder> <size>...
//! ```
//!
//! writes `<size>x<size>.png` into the folder for each size. The rasteriser
//! is resvg, the one the window draws its icons with (`src/shell/icons.rs`),
//! so that an icon in a file is the icon the window shows.

use std::error::Error;
use std::path::PathBuf;

use resvg::tiny_skia::{Pixmap, Transform};
use resvg::usvg::{Options, Tree};

const USAGE: &str = "rasterise <drawing.svg> <folder> <size>...";

fn main() -> Result<(), Box<dyn Error>> {
    let mut args = std::env::args().skip(1);
    let drawing = args.next().ok_or(USAGE)?;
    let folder = PathBuf::from(args.next().ok_or(USAGE)?);
    let tree = Tree::from_data(&std::fs::read(&drawing)?, &Options::default())?;
    std::fs::create_dir_all(&folder)?;
    for size in args {
        // A side of an icon: 16 to 512 px.
        let side: u16 = size.parse()?;
        let mut pixmap =
            Pixmap::new(u32::from(side), u32::from(side)).ok_or("a size of nothing")?;
        let scale = f32::from(side) / tree.size().width();
        resvg::render(
            &tree,
            Transform::from_scale(scale, scale),
            &mut pixmap.as_mut(),
        );
        // tiny-skia keeps its colours multiplied by their alpha; a PNG does not.
        let mut plain = Vec::with_capacity(pixmap.pixels().len() * 4);
        for pixel in pixmap.pixels() {
            let colour = pixel.demultiply();
            plain.extend([colour.red(), colour.green(), colour.blue(), colour.alpha()]);
        }
        image::RgbaImage::from_raw(u32::from(side), u32::from(side), plain)
            .ok_or("a picture of another size than its pixels")?
            .save(folder.join(format!("{side}x{side}.png")))?;
    }
    Ok(())
}
