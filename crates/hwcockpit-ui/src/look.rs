// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The window's tokens - colours, type, sizes, spacing - and the fonts
//! (ADR-0077).
//!
//! The tests at the foot hold each token to its value, written out in the
//! test (`TOKENS`), and fail on a value that differs or a token that is
//! missing; the contrast each colour reaches is counted in
//! `look/contrast.rs`.

#![expect(
    clippy::indexing_slicing,
    reason = "indexes from before the lint; replaced by `get` and iterators when this file is next worked on"
)]
use std::sync::Arc;
use std::time::Duration;

use egui::epaint::text::{FontTweak, VariationCoords};
use egui::{Color32, FontData, FontDefinitions, FontFamily, FontId, TextStyle};

/// The colours of one theme: the tokens that have a value in the light
/// theme and another in the dark one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Palette {
    /// The page's ground.
    pub(crate) bg: Color32,
    /// A card's ground.
    pub(crate) bg_panel: Color32,
    /// A sunken ground: a field, a track.
    pub(crate) bg_sunken: Color32,
    /// A row's ground.
    pub(crate) bg_row: Color32,
    /// A row's ground under the pointer.
    pub(crate) bg_row_hot: Color32,
    /// A border.
    pub(crate) line: Color32,
    /// A quiet border.
    pub(crate) line_soft: Color32,
    /// The lines of a scale.
    pub(crate) rule: Color32,
    /// The quiet lines of a scale.
    pub(crate) rule_soft: Color32,
    /// A border that has to be seen.
    pub(crate) line_strong: Color32,
    /// Text.
    pub(crate) ink: Color32,
    /// Text that comes second.
    pub(crate) ink_dim: Color32,
    /// Text that comes last.
    pub(crate) ink_faint: Color32,
    /// The accent.
    pub(crate) accent: Color32,
    /// A good state.
    pub(crate) good: Color32,
    /// A warning.
    pub(crate) warn: Color32,
    /// A fault.
    pub(crate) bad: Color32,
    /// The scrim behind a dialog, unmultiplied ([`colour`]).
    pub(crate) scrim: [u8; 4],
    /// The two layers of a popover's shadow, in their colours for this theme.
    pub(crate) shadow_pop: [Shadow; 2],
    /// The four series' colours: [`SERIES`], or the system's two
    /// colours while a contrast theme forces them.
    pub(crate) series: [Color32; 4],
    /// The six keys of the Wifi page ([`KEYS_LIGHT`], [`KEYS_DARK`]), or
    /// the one ink while a contrast theme forces the colours.
    ///
    /// **A key means nothing** (ADR-0281): it says that this shape is
    /// that row and no more. It is not a series colour, which names an
    /// entity, and it is nobody's state - the palette is held 11 Oklab
    /// units clear of every colour that means something (ADR-0282).
    pub(crate) keys: [Color32; 6],
    /// The system's colours while Windows forces them, in a contrast theme;
    /// none otherwise. What a component draws
    /// differently in that mode asks this ([`forced`]).
    pub(crate) forced: Option<System>,
    /// The colours of the controls drawn in the system's own scheme rather
    /// than in the window's tokens ([`Controls`]).
    pub(crate) controls: Controls,
}

/// The colours of the controls drawn in the system's own scheme - a box, a
/// round button, a track, a progress bar, a plain field, a spin button -, dark
/// or light as the theme is (`DARK_CONTROLS`, `LIGHT_CONTROLS`), read off the
/// pictures as each component's comment says. One place for what eight
/// components wrote out each for itself. A contrast theme takes the scheme its
/// ground is in, as those components did by [`Palette::is_dark`]; what a
/// component draws in the system's colours there, it still asks
/// [`Palette::forced`] for first.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Controls {
    /// The ground of a box, a round button and a plain field.
    pub(crate) field: Color32,
    /// Their edge.
    pub(crate) edge: Color32,
    /// The ground and the edge of a round button that is switched off.
    pub(crate) field_off: Color32,
    pub(crate) edge_off: Color32,
    /// The tick, or the bar, on a box filled with the accent.
    pub(crate) mark: Color32,
    /// The text in a plain field.
    pub(crate) field_ink: Color32,
    /// The fill of a ticked box in the list of the board's values, which is
    /// not the window's accent.
    pub(crate) check: Color32,
    /// A track's ground, its edge, and the edge of the part the accent
    /// fills.
    pub(crate) track: Color32,
    pub(crate) track_edge: Color32,
    pub(crate) track_filled: Color32,
    /// The edge of a progress bar's track, whose ground is `track`.
    pub(crate) progress_edge: Color32,
    /// The spin buttons' ground, their arrow, and the arrow of the half
    /// under the pointer.
    pub(crate) spin: [Color32; 3],
}

/// The controls in the dark scheme.
pub(crate) const DARK_CONTROLS: Controls = Controls {
    field: Color32::from_rgb(0x3b, 0x3b, 0x3b),
    edge: Color32::from_rgb(0x85, 0x85, 0x85),
    field_off: Color32::from_rgb(0x3b, 0x3b, 0x3b),
    edge_off: Color32::from_rgb(0x68, 0x68, 0x68),
    mark: Color32::from_rgb(0x3b, 0x3b, 0x3b),
    field_ink: Color32::WHITE,
    check: Color32::from_rgb(0x99, 0xc8, 0xff),
    track: Color32::from_rgb(0x3b, 0x3b, 0x3b),
    track_edge: Color32::from_rgb(0x85, 0x85, 0x85),
    track_filled: Color32::from_rgb(0x85, 0x85, 0x85),
    progress_edge: Color32::from_rgb(0x5f, 0x5f, 0x5f),
    spin: [
        Color32::from_rgb(0x2c, 0x2c, 0x2c),
        Color32::from_rgb(0x9f, 0x9f, 0x9f),
        Color32::from_rgb(0xd1, 0xd1, 0xd1),
    ],
};

/// The controls in the light scheme.
pub(crate) const LIGHT_CONTROLS: Controls = Controls {
    field: Color32::WHITE,
    edge: Color32::from_rgb(0x76, 0x76, 0x76),
    field_off: Color32::from_rgb(0xf8, 0xf8, 0xf8),
    edge_off: Color32::from_rgb(0xcd, 0xcd, 0xcd),
    mark: Color32::WHITE,
    field_ink: Color32::BLACK,
    check: Color32::from_rgb(0x00, 0x75, 0xff),
    track: Color32::from_rgb(0xef, 0xef, 0xef),
    track_edge: Color32::from_rgb(0xb2, 0xb2, 0xb2),
    track_filled: Color32::from_rgb(0x40, 0x76, 0x7f),
    progress_edge: Color32::from_rgb(0xb2, 0xb2, 0xb2),
    spin: [
        Color32::from_rgb(0xfc, 0xfc, 0xfc),
        Color32::from_rgb(0x8b, 0x8b, 0x8b),
        Color32::from_rgb(0x63, 0x63, 0x63),
    ],
};

/// The controls in the scheme `dark` names, for a component that knows the
/// scheme by something other than its palette - the theme chosen, egui's
/// visuals.
pub(crate) const fn controls(dark: bool) -> Controls {
    if dark { DARK_CONTROLS } else { LIGHT_CONTROLS }
}

impl Palette {
    /// Whether the window draws dark: the dark theme, or a contrast theme
    /// on a dark ground, as the forced palette's ground says.
    pub(crate) fn is_dark(&self) -> bool {
        self.forced
            .map_or(self.bg == DARK.bg, |system| system.dark())
    }

    /// The ring of the keyboard's focus: `accent`, and `Highlight` while a
    /// contrast theme forces the colours (measured on 2026-11-02).
    pub(crate) fn focus(&self) -> Color32 {
        self.forced.map_or(self.accent, |system| system.highlight)
    }

    /// What is secondary to a reading - where it has been this hour, the
    /// second half of a pair, the lines of a scale, a track's edge - in its
    /// own colour, and `GrayText` while a contrast theme forces the colours.
    pub(crate) fn secondary(&self, colour: Color32) -> Color32 {
        self.forced.map_or(colour, |system| system.gray_text)
    }

    /// What marks or points at something - a limit, a threshold, the hour
    /// chart's mark, the warmest or a hot core -: its own colour, and
    /// `Highlight` in a contrast theme.
    pub(crate) fn mark(&self, colour: Color32) -> Color32 {
        self.forced.map_or(colour, |system| system.highlight)
    }

    /// A ground tinted with a colour (a mix of it and the ground): `tinted`,
    /// and the bare `ground` while a contrast theme forces the colours, as
    /// every ground becomes `Canvas` there - a mix of the system's two
    /// colours would be a grey of neither (measured on 2026-11-02: the
    /// dialog's accented button, a chosen option).
    pub(crate) fn tint(&self, tinted: Color32, ground: Color32) -> Color32 {
        if self.forced.is_some() {
            ground
        } else {
            tinted
        }
    }

    /// The colour of a link's text and glyph: its own colour, and `LinkText`
    /// while a contrast theme forces the colours, as every link is drawn
    /// there (measured on 2026-11-02: the side bar's entries and their
    /// badges).
    pub(crate) fn link(&self, colour: Color32) -> Color32 {
        self.forced.map_or(colour, |system| system.link_text)
    }

    /// The ink of a text written on a fill of colour - a core's number on
    /// its bar -: black or white, whichever stands further apart from the
    /// fill. The two ratios multiply to 21 on any colour, so the greater
    /// is never under 4.58:1. While a contrast theme forces the colours,
    /// `HighlightText` on `Highlight`, `CanvasText` on `Canvas`, and
    /// `Canvas` on anything else, which is `CanvasText` there
    /// (`a_text_on_a_fill_of_colour_is_written_at_4_5_to_1_or_better` in
    /// `look/contrast.rs`).
    pub(crate) fn ink_on(&self, fill: Color32) -> Color32 {
        if let Some(system) = self.forced {
            return if fill == system.highlight {
                system.highlight_text
            } else if fill == system.canvas {
                system.canvas_text
            } else {
                system.canvas
            };
        }
        // Black against the fill and the fill against white: whichever
        // ratio is the greater, its ink.
        let fill = luminance(fill) + 0.05;
        if fill / 0.05 >= 1.05 / fill {
            Color32::BLACK
        } else {
            Color32::WHITE
        }
    }
}

/// The system colours of a contrast theme, by the names they are known by
/// (`hwcockpit_platform::desktop::appearance`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct System {
    pub(crate) canvas: Color32,
    pub(crate) canvas_text: Color32,
    pub(crate) link_text: Color32,
    pub(crate) gray_text: Color32,
    pub(crate) highlight: Color32,
    pub(crate) highlight_text: Color32,
    pub(crate) button_face: Color32,
    /// `ButtonText`, which `ButtonBorder` is as well.
    pub(crate) button_text: Color32,
}

impl System {
    /// The colours Windows reported.
    pub(crate) fn of(colours: hwcockpit_platform::desktop::appearance::ContrastColours) -> Self {
        let rgb = |[red, green, blue]: [u8; 3]| Color32::from_rgb(red, green, blue);
        Self {
            canvas: rgb(colours.canvas),
            canvas_text: rgb(colours.canvas_text),
            link_text: rgb(colours.link_text),
            gray_text: rgb(colours.gray_text),
            highlight: rgb(colours.highlight),
            highlight_text: rgb(colours.highlight_text),
            button_face: rgb(colours.button_face),
            button_text: rgb(colours.button_text),
        }
    }

    /// Whether the ground is the darker of ground and text.
    pub(crate) fn dark(&self) -> bool {
        oklab(self.canvas)[0] < oklab(self.canvas_text)[0]
    }
}

/// The edge of a bar's track in a contrast theme, a 1 px line in `GrayText`
/// 1 px outside the track (added 2026-10-23): the track is the
/// scale's length, and its ground is `Canvas` on `Canvas` there. Nothing
/// otherwise.
pub(crate) fn track_edge(
    painter: &egui::Painter,
    rect: egui::Rect,
    radius: f32,
    palette: &Palette,
) {
    if let Some(system) = palette.forced {
        painter.rect_stroke(
            rect.expand(1.0),
            egui::CornerRadius::same(corner(radius + 1.0)),
            egui::Stroke::new(1.0, system.gray_text),
            egui::StrokeKind::Outside,
        );
    }
}

/// A pixel of `Canvas` round a mark that stands on a bar of its own colour,
/// in a contrast theme. Nothing otherwise.
pub(crate) fn lifted(painter: &egui::Painter, rect: egui::Rect, palette: &Palette) {
    if let Some(system) = palette.forced {
        painter.rect_stroke(
            rect,
            egui::CornerRadius::ZERO,
            egui::Stroke::new(1.0, system.canvas),
            egui::StrokeKind::Outside,
        );
    }
}

/// A corner in points as egui's byte.
fn corner(points: f32) -> u8 {
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "clamped to a byte"
    )]
    let byte = points.round().clamp(0.0, 255.0) as u8;
    byte
}

/// What Windows asks of the window's look beside its theme (ADR-0218,
/// "Accessibility"): a contrast theme, and no animation.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct Asked {
    /// The contrast theme's colours, while one is on.
    pub(crate) contrast: Option<System>,
    /// Whether Windows' animation effects are off - reduced motion
    /// (ADR-0112).
    pub(crate) still: bool,
}

/// One part of [`Asked`]: asked of Windows, or fixed.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) enum Held<T> {
    #[default]
    Asked,
    Fixed(T),
}

impl<T> Held<T> {
    fn or_ask(self, ask: impl FnOnce() -> T) -> T {
        match self {
            Self::Asked => ask(),
            Self::Fixed(value) => value,
        }
    }
}

/// What of [`Asked`] stands fixed rather than asked of Windows: the made-up
/// `--mock-contrast=` and `--mock-motion=` (`mock.rs`), so that a picture
/// or a test does not depend on the machine it runs on.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct Fixed {
    /// The contrast theme, or none.
    pub(crate) contrast: Held<Option<System>>,
    /// Whether the window moves nothing.
    pub(crate) still: Held<bool>,
}

impl Fixed {
    /// What stands now: the fixed parts, and the rest asked of Windows
    /// (`hwcockpit_platform::desktop::appearance`) - which is not asked what is fixed.
    pub(crate) fn asked(self) -> Asked {
        Asked {
            contrast: self.contrast.or_ask(|| {
                hwcockpit_platform::desktop::appearance::contrast_theme().map(System::of)
            }),
            still: self
                .still
                .or_ask(|| !hwcockpit_platform::desktop::appearance::animations_on()),
        }
    }
}

/// Whether the window moves nothing, as Windows' animation effects switched
/// off ask: what the context was last told ([`hold_still`]); a context
/// never told moves.
pub(crate) fn still(ctx: &egui::Context) -> bool {
    ctx.data(|data| data.get_temp::<bool>(still_id()))
        .unwrap_or(false)
}

/// Tells the context whether the window moves nothing ([`still`]).
pub(crate) fn hold_still(ctx: &egui::Context, still: bool) {
    ctx.data_mut(|data| data.insert_temp(still_id(), still));
}

fn still_id() -> egui::Id {
    egui::Id::NULL.with("look::still")
}

/// How long a transition of `duration` takes: no time at all where the
/// window moves nothing.
pub(crate) fn lasting(ctx: &egui::Context, duration: Duration) -> Duration {
    if still(ctx) { Duration::ZERO } else { duration }
}

/// The easing `ease`, the cubic Bézier curve (0.25, 0.1, 0.25, 1).
pub(crate) const EASE: [f32; 4] = [0.25, 0.1, 0.25, 1.0];

/// [`EASE_OUT`] as egui's animations take a curve.
pub(crate) fn ease_out(progress: f32) -> f32 {
    eased(EASE_OUT, progress)
}

/// [`EASE`] as egui's animations take a curve.
pub(crate) fn ease(progress: f32) -> f32 {
    eased(EASE, progress)
}

/// How far a chevron has turned towards open, from 0 to 1: over `duration`
/// along `curve` as its turn runs, at once where the
/// window moves nothing ([`still`]) - and at once the first time it is
/// drawn, as a transition has nothing to run from then.
pub(crate) fn turned(
    ctx: &egui::Context,
    id: egui::Id,
    open: bool,
    duration: Duration,
    curve: fn(f32) -> f32,
) -> f32 {
    ctx.animate_bool_with_time_and_easing(id, open, lasting(ctx, duration).as_secs_f32(), curve)
}

/// A chevron's points `share` of the way from `closed` to `open`: turned
/// clockwise about `centre` by as much of a quarter, as `rotate(90deg)`
/// turns its box, and moved by as much of what lies between that and the
/// points measured open - so that it ends where those stand.
pub(crate) fn turning(
    closed: &[egui::Pos2],
    open: &[egui::Pos2],
    centre: egui::Pos2,
    share: f32,
) -> Vec<egui::Pos2> {
    let turn = |point: egui::Pos2, quarter: f32| {
        let (sin, cos) = (quarter * std::f32::consts::FRAC_PI_2).sin_cos();
        let (x, y) = (point.x - centre.x, point.y - centre.y);
        egui::pos2(centre.x + x * cos - y * sin, centre.y + x * sin + y * cos)
    };
    closed
        .iter()
        .zip(open)
        .map(|(closed, open)| {
            let whole = turn(*closed, 1.0);
            turn(*closed, share) + (*open - whole) * share
        })
        .collect()
}

/// A fixed contrast theme on a dark ground (measured on 2026-11-02): what
/// the pictures in a contrast theme are taken in, and the made-up
/// `--mock-contrast=black`.
pub(crate) const CONTRAST_BLACK: System = System {
    canvas: Color32::from_rgb(0, 0, 0),
    canvas_text: Color32::from_rgb(255, 255, 255),
    link_text: Color32::from_rgb(255, 255, 0),
    gray_text: Color32::from_rgb(63, 242, 63),
    highlight: Color32::from_rgb(26, 235, 255),
    highlight_text: Color32::from_rgb(0, 0, 0),
    button_face: Color32::from_rgb(0, 0, 0),
    button_text: Color32::from_rgb(255, 255, 255),
};

/// The same on a light ground: `--mock-contrast=white`.
pub(crate) const CONTRAST_WHITE: System = System {
    canvas: Color32::from_rgb(255, 255, 255),
    canvas_text: Color32::from_rgb(0, 0, 0),
    link_text: Color32::from_rgb(0, 0, 159),
    gray_text: Color32::from_rgb(96, 0, 0),
    highlight: Color32::from_rgb(55, 0, 110),
    highlight_text: Color32::from_rgb(255, 255, 255),
    button_face: Color32::from_rgb(255, 255, 255),
    button_text: Color32::from_rgb(0, 0, 0),
};

/// The window's tokens while a contrast theme forces the colours (measured
/// on 2026-11-02): a ground becomes `Canvas`, text and every border
/// `CanvasText`, a shadow nothing.
///
/// The tokens of a state, the accent and the series are no grounds in the
/// window but text, a bar or a line: `CanvasText`, for a reading's bar and
/// a state's dot; the series alternate `CanvasText` and `Highlight`.
/// What a component draws in another system colour there - a mark in
/// `Highlight`, a track's edge in `GrayText` - it asks [`Palette::forced`]
/// for.
///
/// The scrim keeps its alpha on `Canvas`, as a ground does.
pub(crate) fn forced(system: System) -> Palette {
    let (ground, ink) = (system.canvas, system.canvas_text);
    let alpha = if system.dark() {
        DARK.scrim[3]
    } else {
        LIGHT.scrim[3]
    };
    let none = Shadow {
        x: 0,
        y: 0,
        blur: 0,
        spread: 0,
        colour: [0, 0, 0, 0],
    };
    Palette {
        bg: ground,
        bg_panel: ground,
        bg_sunken: ground,
        bg_row: ground,
        bg_row_hot: ground,
        line: ink,
        line_soft: ink,
        rule: ink,
        rule_soft: ink,
        line_strong: ink,
        ink,
        ink_dim: ink,
        ink_faint: ink,
        accent: ink,
        good: ink,
        warn: ink,
        bad: ink,
        scrim: rgba(ground.r(), ground.g(), ground.b(), alpha),
        shadow_pop: [none, none],
        series: [ink, system.highlight, ink, system.highlight],
        // A contrast theme keeps the forms and drops the keys: the ring
        // round the picked shape and the fill of our own carry the page
        // without them (ADR-0281).
        keys: [ink; 6],
        forced: Some(system),
        controls: controls(system.dark()),
    }
}

/// One layer of a shadow, in points.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Shadow {
    pub(crate) x: i8,
    pub(crate) y: i8,
    pub(crate) blur: u8,
    pub(crate) spread: i8,
    /// Unmultiplied ([`colour`]).
    pub(crate) colour: [u8; 4],
}

/// A colour with alpha, `rgb(r g b / a)`, the alpha as a byte - kept
/// unmultiplied, because egui's [`Color32`] premultiplies and a
/// channel does not come back whole from it.
const fn rgba(r: u8, g: u8, b: u8, alpha_255: u8) -> [u8; 4] {
    [r, g, b, alpha_255]
}

/// An unmultiplied colour, as egui paints it.
pub(crate) fn colour([r, g, b, a]: [u8; 4]) -> Color32 {
    Color32::from_rgba_unmultiplied(r, g, b, a)
}

/// Two colours mixed in sRGB, `share` per cent of `a`: channel by channel
/// as they are written, without going to linear light.
pub(crate) fn mix_srgb(a: Color32, share: f32, b: Color32) -> Color32 {
    let channel = |a: u8, b: u8| {
        let mixed = f32::from(a) * share + f32::from(b) * (1.0 - share);
        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "a mix of two bytes is a byte"
        )]
        let byte = mixed.round().clamp(0.0, 255.0) as u8;
        byte
    };
    Color32::from_rgb(
        channel(a.r(), b.r()),
        channel(a.g(), b.g()),
        channel(a.b(), b.b()),
    )
}

/// Two opaque colours mixed in Oklab, `share` per cent of `a`: both taken
/// to Oklab, mixed there and brought back (Oklab as Björn Ottosson defines
/// it, with the matrices of that definition).
pub(crate) fn mix_oklab(a: Color32, share: f32, b: Color32) -> Color32 {
    let (a, b) = (oklab(a), oklab(b));
    let mixed = [0, 1, 2].map(|at| a[at] * share + b[at] * (1.0 - share));
    from_oklab(mixed)
}

/// An opaque colour's relative luminance, as WCAG 2.2 counts it: its
/// channels in linear light, weighted.
fn luminance(colour: Color32) -> f32 {
    0.2126 * linear(colour.r()) + 0.7152 * linear(colour.g()) + 0.0722 * linear(colour.b())
}

/// A gamma-encoded channel in linear light.
fn linear(byte: u8) -> f32 {
    let value = f32::from(byte) / 255.0;
    if value <= 0.040_45 {
        value / 12.92
    } else {
        ((value + 0.055) / 1.055).powf(2.4)
    }
}

/// A channel in linear light, gamma-encoded as a byte.
fn encoded(value: f32) -> u8 {
    let value = value.clamp(0.0, 1.0);
    let value = if value <= 0.003_130_8 {
        value * 12.92
    } else {
        1.055 * value.powf(1.0 / 2.4) - 0.055
    };
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "clamped to between 0 and 255"
    )]
    let byte = (value * 255.0).round().clamp(0.0, 255.0) as u8;
    byte
}

fn oklab(colour: Color32) -> [f32; 3] {
    let (red, green, blue) = (linear(colour.r()), linear(colour.g()), linear(colour.b()));
    // The cones' responses, long, medium and short.
    let long = 0.412_221_47 * red + 0.536_332_55 * green + 0.051_445_99 * blue;
    let medium = 0.211_903_5 * red + 0.680_699_5 * green + 0.107_396_96 * blue;
    let short = 0.088_302_46 * red + 0.281_718_85 * green + 0.629_978_7 * blue;
    let (long, medium, short) = (long.cbrt(), medium.cbrt(), short.cbrt());
    [
        0.210_454_26 * long + 0.793_617_8 * medium - 0.004_072_047 * short,
        1.977_998_5 * long - 2.428_592_2 * medium + 0.450_593_7 * short,
        0.025_904_037 * long + 0.782_771_77 * medium - 0.808_675_77 * short,
    ]
}

fn from_oklab([lightness, green_red, blue_yellow]: [f32; 3]) -> Color32 {
    let long = lightness + 0.396_337_78 * green_red + 0.215_803_76 * blue_yellow;
    let medium = lightness - 0.105_561_346 * green_red - 0.063_854_17 * blue_yellow;
    let short = lightness - 0.089_484_18 * green_red - 1.291_485_5 * blue_yellow;
    let (long, medium, short) = (long.powi(3), medium.powi(3), short.powi(3));
    Color32::from_rgb(
        encoded(4.076_741_7 * long - 3.307_711_6 * medium + 0.230_969_94 * short),
        encoded(-1.268_438 * long + 2.609_757_4 * medium - 0.341_319_38 * short),
        encoded(-0.004_196_086_3 * long - 0.703_418_6 * medium + 1.707_614_7 * short),
    )
}

/// The light theme.
pub(crate) const LIGHT: Palette = Palette {
    bg: Color32::from_rgb(0xf4, 0xf6, 0xf8),
    bg_panel: Color32::from_rgb(0xff, 0xff, 0xff),
    bg_sunken: Color32::from_rgb(0xee, 0xf1, 0xf5),
    bg_row: Color32::from_rgb(0xf7, 0xf9, 0xfb),
    bg_row_hot: Color32::from_rgb(0xf0, 0xf3, 0xf7),
    line: Color32::from_rgb(0xdd, 0xe3, 0xea),
    line_soft: Color32::from_rgb(0xea, 0xee, 0xf3),
    rule: Color32::from_rgb(0xdd, 0xe3, 0xea),
    rule_soft: Color32::from_rgb(0xea, 0xee, 0xf3),
    line_strong: Color32::from_rgb(0x83, 0x89, 0x90),
    ink: Color32::from_rgb(0x12, 0x18, 0x1f),
    ink_dim: Color32::from_rgb(0x4a, 0x57, 0x64),
    ink_faint: Color32::from_rgb(0x63, 0x6f, 0x7c),
    accent: Color32::from_rgb(0x0a, 0x76, 0x88),
    good: Color32::from_rgb(0x15, 0x7a, 0x4e),
    warn: Color32::from_rgb(0x8a, 0x5b, 0x00),
    bad: Color32::from_rgb(0xb3, 0x24, 0x2c),
    // rgb(15 23 32 / 0.35)
    scrim: rgba(15, 23, 32, 89),
    shadow_pop: [
        // 0 1px 2px rgb(16 24 32 / 0.08)
        Shadow {
            x: 0,
            y: 1,
            blur: 2,
            spread: 0,
            colour: rgba(16, 24, 32, 20),
        },
        // 0 18px 40px -22px rgb(16 24 32 / 0.35)
        Shadow {
            x: 0,
            y: 18,
            blur: 40,
            spread: -22,
            colour: rgba(16, 24, 32, 89),
        },
    ],
    series: SERIES,
    keys: KEYS_LIGHT,
    forced: None,
    controls: LIGHT_CONTROLS,
};

/// The dark theme.
pub(crate) const DARK: Palette = Palette {
    bg: Color32::from_rgb(0x0d, 0x10, 0x14),
    bg_panel: Color32::from_rgb(0x14, 0x18, 0x1e),
    bg_sunken: Color32::from_rgb(0x09, 0x0b, 0x0e),
    bg_row: Color32::from_rgb(0x17, 0x1c, 0x22),
    bg_row_hot: Color32::from_rgb(0x1e, 0x24, 0x2c),
    line: Color32::from_rgb(0x24, 0x2c, 0x35),
    line_soft: Color32::from_rgb(0x1b, 0x22, 0x2a),
    rule: Color32::from_rgb(0x32, 0x3c, 0x48),
    rule_soft: Color32::from_rgb(0x32, 0x3c, 0x48),
    line_strong: Color32::from_rgb(0x68, 0x70, 0x78),
    ink: Color32::from_rgb(0xdd, 0xe4, 0xea),
    ink_dim: Color32::from_rgb(0x94, 0xa1, 0xad),
    ink_faint: Color32::from_rgb(0x80, 0x8c, 0x96),
    accent: Color32::from_rgb(0x56, 0xb6, 0xc2),
    good: Color32::from_rgb(0x64, 0xb9, 0x7f),
    warn: Color32::from_rgb(0xd9, 0xa4, 0x41),
    bad: Color32::from_rgb(0xe2, 0x68, 0x6b),
    // rgb(0 0 0 / 0.55)
    scrim: rgba(0, 0, 0, 140),
    shadow_pop: [
        // 0 1px 2px rgb(0 0 0 / 0.5)
        Shadow {
            x: 0,
            y: 1,
            blur: 2,
            spread: 0,
            colour: rgba(0, 0, 0, 128),
        },
        // 0 18px 40px -22px rgb(0 0 0 / 0.9)
        Shadow {
            x: 0,
            y: 18,
            blur: 40,
            spread: -22,
            colour: rgba(0, 0, 0, 230),
        },
    ],
    series: SERIES,
    keys: KEYS_DARK,
    forced: None,
    controls: DARK_CONTROLS,
};

/// The four series' colours: the same four in both themes.
pub(crate) const SERIES: [Color32; 4] = [
    Color32::from_rgb(0x2f, 0x9f, 0xb8),
    Color32::from_rgb(0xbd, 0x83, 0x1f),
    Color32::from_rgb(0x92, 0x70, 0xd4),
    Color32::from_rgb(0xac, 0x4e, 0x87),
];

/// The six keys of the Wifi page in the light theme, and [`KEYS_DARK`]
/// in the dark one (ADR-0282).
///
/// **Two sets and not one**, which is what the four series manage with:
/// six colours do not fit the narrow band where both themes hold, and
/// the search found three that do. The hues are the same in both, so
/// that the palette is recognisably one thing either way.
///
/// Every one of them was measured before it was drawn: at least 3:1 on
/// each of the five grounds of its theme, at least 11 Oklab units (x100)
/// from `accent`, `good`, `warn`, `bad` and the four [`SERIES`], and at
/// least 9 from each other. `look/contrast.rs` counts all three on every
/// run.
pub(crate) const KEYS_LIGHT: [Color32; 6] = [
    Color32::from_rgb(0x2e, 0x50, 0x78),
    Color32::from_rgb(0x35, 0x35, 0x94),
    Color32::from_rgb(0x66, 0x3d, 0x9c),
    Color32::from_rgb(0x93, 0x27, 0xa3),
    Color32::from_rgb(0x82, 0x31, 0x6a),
    Color32::from_rgb(0x6b, 0x29, 0x3a),
];

/// The same six hues in the dark theme ([`KEYS_LIGHT`]).
pub(crate) const KEYS_DARK: [Color32; 6] = [
    Color32::from_rgb(0x34, 0x7d, 0xd1),
    Color32::from_rgb(0x5b, 0x5b, 0xf0),
    Color32::from_rgb(0x8e, 0x40, 0xf5),
    Color32::from_rgb(0xcf, 0x5c, 0xe0),
    Color32::from_rgb(0xd9, 0x79, 0xbc),
    Color32::from_rgb(0xd6, 0x20, 0x51),
];

/// The four series' dashes, dash and gap in turn: none for a solid line.
pub(crate) const SERIES_DASH: [&[f32]; 4] = [&[], &[8.0, 3.0], &[2.0, 2.5], &[8.0, 3.0, 2.0, 3.0]];

/// The type sizes, in points (ADR-0072).
pub(crate) mod size {
    pub(crate) const CAPS: f32 = 10.5;
    pub(crate) const SMALL: f32 = 11.0;
    pub(crate) const NOTE: f32 = 11.5;
    pub(crate) const TEXT: f32 = 12.0;
    pub(crate) const DETAIL: f32 = 12.5;
    pub(crate) const BODY: f32 = 14.0;
    pub(crate) const HEAD: f32 = 14.0;
    pub(crate) const GLYPH: f32 = 15.0;
    pub(crate) const GAUGE: f32 = 17.0;
    pub(crate) const BIG: f32 = 26.0;
}

/// The radius of a card's corners.
pub(crate) const RADIUS: f32 = 6.0;
/// The gap between cards.
pub(crate) const GAP: f32 = 12.0;
/// The width a page is drawn for, and the wide one (ADR-0135).
pub(crate) const PAGE_WIDTH: f32 = 1180.0;
pub(crate) const PAGE_WIDTH_WIDE: f32 = 1600.0;
/// The spacing steps (ADR-0112).
pub(crate) const SPACE: [f32; 8] = [2.0, 4.0, 6.0, 8.0, 10.0, 12.0, 14.0, 16.0];
/// The duration of a transition, and its easing: `ease-out`, the cubic
/// Bézier curve (0, 0, 0.58, 1).
pub(crate) const DUR: Duration = Duration::from_millis(240);
pub(crate) const EASE_OUT: [f32; 4] = [0.0, 0.0, 0.58, 1.0];
/// The easing `ease-in-out`, the cubic Bézier curve (0.42, 0, 0.58, 1).
pub(crate) const EASE_IN_OUT: [f32; 4] = [0.42, 0.0, 0.58, 1.0];

/// How far a cubic Bézier easing (x1, y1, x2, y2) has come at
/// `progress` of its time, both from 0 to 1: the curve's `x` solved for
/// `progress` by halving, and its `y` there.
pub(crate) fn eased([x1, y1, x2, y2]: [f32; 4], progress: f32) -> f32 {
    let progress = progress.clamp(0.0, 1.0);
    let at = |a: f32, b: f32, t: f32| {
        let u = 1.0 - t;
        3.0 * u * u * t * a + 3.0 * u * t * t * b + t * t * t
    };
    let (mut low, mut high) = (0.0_f32, 1.0_f32);
    for _ in 0..32 {
        let middle = f32::midpoint(low, high);
        if at(x1, x2, middle) < progress {
            low = middle;
        } else {
            high = middle;
        }
    }
    at(y1, y2, f32::midpoint(low, high))
}
/// The least size of a target for the pointer.
pub(crate) const TARGET: f32 = 24.0;
/// Which layer lies over which.
pub(crate) mod z {
    pub(crate) const READOUT: i32 = 2;
    pub(crate) const POPOVER: i32 = 20;
    pub(crate) const SKIP: i32 = 30;
    pub(crate) const OVERLAY: i32 = 40;
    pub(crate) const DIALOG: i32 = 41;
    pub(crate) const TOAST: i32 = 50;
}

/// The body text's line, as a factor of its size.
pub(crate) const LINE_HEIGHT: f32 = 1.45;

/// The family of text set at weight 600 - a heading of the first and the
/// second level.
pub(crate) const SEMIBOLD: &str = "semibold";

/// The family of text set at weight 700: what is strong among text at
/// weight 400.
pub(crate) const BOLD: &str = "bold";

/// The body font at a size.
pub(crate) fn body(size: f32) -> FontId {
    FontId::proportional(size)
}

/// The body font at weight 600 at a size.
pub(crate) fn semibold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(SEMIBOLD.into()))
}

/// The body font at weight 700 at a size.
pub(crate) fn bold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(BOLD.into()))
}

/// The font of the readings and the axes.
pub(crate) fn mono(size: f32) -> FontId {
    FontId::new(size, FontFamily::Monospace)
}

/// Segoe UI Variable and Cascadia Mono, read from the system's fonts folder
/// at start rather than shipped: neither may be redistributed.
///
/// Segoe UI Variable's default instance is its "Text" at weight 400 (`wght`
/// 400, `opsz` 10.5, read from its `fvar` table on 2026-10-30). Weight 600 is
/// the same file at another coordinate of `wght`, under [`SEMIBOLD`]: egui
/// draws no bold of its own; weight 700 likewise, under [`BOLD`].
///
/// Segoe UI Symbol stands behind the two Segoe faces, before Cascadia Mono:
/// the start screen's marks "✓" and "✕" are not in Segoe UI Variable, and
/// are taken from there.
///
/// **Windows 10 has neither** Segoe UI Variable nor, as a rule, Cascadia
/// Mono: every text was then set in Segoe UI Symbol,
/// and with no symbol font either no text was drawn at all. Where one of
/// the two cannot be read, the face Windows 10 and 11 both ship stands in:
/// Segoe UI with its semibold and bold files for the first, Consolas for
/// the second ([`fonts_from`]). Only then - where the first choice is read,
/// nothing is loaded beside it and the window draws exactly as before.
pub(crate) fn fonts() -> FontDefinitions {
    let folder = std::env::var("WINDIR").unwrap_or_else(|_| String::from("C:\\Windows"));
    fonts_from(|file: &str| {
        let path = std::path::Path::new(&folder).join("Fonts").join(file);
        std::fs::read(&path)
            .map_err(|error| tracing::warn!(%error, path = %path.display(), "font not read"))
            .ok()
    })
}

/// The faces Windows 10 and 11 both ship, by the name egui knows each by and
/// its file: what stands in for Segoe UI Variable, at 400, 600 and 700.
const SEGOE_UI: [(&str, &str); 3] = [
    ("segoe-ui", "segoeui.ttf"),
    ("segoe-ui-semibold", "seguisb.ttf"),
    ("segoe-ui-bold", "segoeuib.ttf"),
];

/// And what stands in for Cascadia Mono.
const CONSOLAS: (&str, &str) = ("consolas", "consola.ttf");

/// [`fonts`], with the system's fonts folder read through `read`.
fn fonts_from(read: impl Fn(&str) -> Option<Vec<u8>>) -> FontDefinitions {
    let mut fonts = FontDefinitions::empty();
    let semibold = FontFamily::Name(SEMIBOLD.into());
    let bold = FontFamily::Name(BOLD.into());
    if let Some(bytes) = read("SegUIVar.ttf") {
        fonts.font_data.insert(
            "segoe".into(),
            Arc::new(FontData::from_owned(bytes.clone())),
        );
        for (name, weight) in [("segoe-semibold", 600.0), ("segoe-bold", 700.0)] {
            let tweak = FontTweak {
                coords: VariationCoords::new([(b"wght", weight)]),
                ..FontTweak::default()
            };
            fonts.font_data.insert(
                name.into(),
                Arc::new(FontData::from_owned(bytes.clone()).tweak(tweak)),
            );
        }
        fonts
            .families
            .entry(FontFamily::Proportional)
            .or_default()
            .push("segoe".into());
        fonts
            .families
            .entry(semibold.clone())
            .or_default()
            .push("segoe-semibold".into());
        fonts
            .families
            .entry(bold.clone())
            .or_default()
            .push("segoe-bold".into());
    } else {
        // Windows 10: Segoe UI, a file for each weight.
        for ((name, file), family) in
            SEGOE_UI
                .into_iter()
                .zip([FontFamily::Proportional, semibold.clone(), bold.clone()])
        {
            if let Some(bytes) = read(file) {
                fonts
                    .font_data
                    .insert(name.into(), Arc::new(FontData::from_owned(bytes)));
                fonts.families.entry(family).or_default().push(name.into());
            }
        }
    }
    if let Some(bytes) = read("seguisym.ttf") {
        fonts
            .font_data
            .insert("symbol".into(), Arc::new(FontData::from_owned(bytes)));
    }
    if let Some(bytes) = read("CascadiaMono.ttf") {
        fonts
            .font_data
            .insert("cascadia".into(), Arc::new(FontData::from_owned(bytes)));
        fonts
            .families
            .entry(FontFamily::Monospace)
            .or_default()
            .push("cascadia".into());
    } else if let Some(bytes) = read(CONSOLAS.1) {
        // Windows 10 without the terminal's font: Consolas.
        fonts
            .font_data
            .insert(CONSOLAS.0.into(), Arc::new(FontData::from_owned(bytes)));
        fonts
            .families
            .entry(FontFamily::Monospace)
            .or_default()
            .push(CONSOLAS.0.into());
    }
    // Each family falls back on the others, so that none is ever empty.
    let all: Vec<String> = [
        "segoe",
        "segoe-semibold",
        "segoe-bold",
        SEGOE_UI[0].0,
        SEGOE_UI[1].0,
        SEGOE_UI[2].0,
        "symbol",
        "cascadia",
        CONSOLAS.0,
    ]
    .into_iter()
    .filter(|name| fonts.font_data.contains_key(*name))
    .map(String::from)
    .collect();
    for family in [
        FontFamily::Proportional,
        semibold,
        bold,
        FontFamily::Monospace,
    ] {
        let list = fonts.families.entry(family).or_default();
        for name in &all {
            if !list.contains(name) {
                list.push(name.clone());
            }
        }
    }
    fonts
}

/// Applies the type and both palettes to a context, each to its theme of
/// egui's, draws in the dark or the light one, and gives it the icons.
pub(crate) fn apply(ctx: &egui::Context, dark: bool) {
    ctx.set_fonts(fonts());
    // The loader that turns the icons' SVG into textures, and the icons
    // themselves (`shell/icons.rs`).
    egui_extras::install_image_loaders(ctx);
    crate::shell::icons::install(ctx);
    for (theme, palette) in [(egui::Theme::Light, LIGHT), (egui::Theme::Dark, DARK)] {
        ctx.style_mut_of(theme, |style| {
            style.text_styles = [
                (TextStyle::Small, body(size::TEXT)),
                (TextStyle::Body, body(size::BODY)),
                (TextStyle::Button, body(size::BODY)),
                (TextStyle::Heading, semibold(size::HEAD)),
                (TextStyle::Monospace, mono(size::TEXT)),
            ]
            .into();
            // A scroll bar beside the content, as the window's, not floating
            // over the cards' right edge.
            style.spacing.scroll = egui::style::ScrollStyle::solid();
            visuals(&mut style.visuals, &palette);
        });
    }
    // egui's own keys for its zoom step by a tenth; the window's step through
    // its own stops and store what they reach (`shell/zoom.rs`).
    ctx.options_mut(|options| options.zoom_with_keyboard = false);
    show_theme(ctx, dark);
}

/// egui's own colours - its panels, a text field's selection and caret -
/// from a palette.
fn visuals(visuals: &mut egui::Visuals, palette: &Palette) {
    visuals.panel_fill = palette.bg;
    visuals.window_fill = palette.bg_panel;
    visuals.extreme_bg_color = palette.bg_sunken;
    visuals.override_text_color = Some(palette.ink);
    // Selected text: in a contrast theme `HighlightText` on `Highlight`, as
    // `::selection` is there.
    if let Some(system) = palette.forced {
        visuals.selection.bg_fill = system.highlight;
        visuals.selection.stroke.color = system.highlight_text;
    } else {
        visuals.selection.bg_fill = palette.accent.gamma_multiply(0.35);
        visuals.selection.stroke.color = palette.accent;
    }
    visuals.widgets.noninteractive.bg_stroke.color = palette.line;
    // The caret of a text field: a line of a pixel in the text's ink.
    visuals.text_cursor.stroke = egui::Stroke::new(1.0, palette.ink);
}

/// Draws the context in a palette: the dark theme or the light one, which
/// [`apply`] set up, and in a contrast theme the system's colours written
/// into the one in use - and the theme's own back again once it is off.
pub(crate) fn show(ctx: &egui::Context, palette: &Palette) {
    let dark = palette.is_dark();
    let theme = if dark {
        egui::Theme::Dark
    } else {
        egui::Theme::Light
    };
    let own = if dark { DARK } else { LIGHT };
    let drawn = if palette.forced.is_some() {
        palette
    } else {
        &own
    };
    ctx.style_mut_of(theme, |style| visuals(&mut style.visuals, drawn));
    show_theme(ctx, dark);
}

/// Draws the context in the dark theme or the light one: both are set up
/// by [`apply`], so a change of theme is no more than this.
pub(crate) fn show_theme(ctx: &egui::Context, dark: bool) {
    ctx.set_theme(if dark {
        egui::Theme::Dark
    } else {
        egui::Theme::Light
    });
}

#[cfg(test)]
pub(crate) mod contrast;
#[cfg(test)]
mod smallest_type;

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use egui::{Color32, FontId, RawInput};

    use super::*;

    /// Every token by name, its value written out: a colour of both themes
    /// as light / dark. The type steps (`size_*`, ADR-0072, ADR-0123) and the
    /// spacing steps (`space_1` to `space_8`) among them.
    const TOKENS: [(&str, &str); 58] = [
        ("accent", "#0a7688 / #56b6c2"),
        ("bad", "#b3242c / #e2686b"),
        ("bg", "#f4f6f8 / #0d1014"),
        ("bg_panel", "#ffffff / #14181e"),
        ("bg_row", "#f7f9fb / #171c22"),
        ("bg_row_hot", "#f0f3f7 / #1e242c"),
        ("bg_sunken", "#eef1f5 / #090b0e"),
        ("dur", "240ms"),
        ("ease", "ease-out"),
        ("gap", "12px"),
        ("good", "#157a4e / #64b97f"),
        ("ink", "#12181f / #dde4ea"),
        ("ink_dim", "#4a5764 / #94a1ad"),
        ("ink_faint", "#636f7c / #808c96"),
        ("line", "#dde3ea / #242c35"),
        ("line_soft", "#eaeef3 / #1b222a"),
        ("line_strong", "#838990 / #687078"),
        ("page_width", "1180px"),
        ("page_width_wide", "1600px"),
        ("radius", "6px"),
        ("rule", "#dde3ea / #323c48"),
        ("rule_soft", "#eaeef3 / #323c48"),
        ("scrim", "rgb(15 23 32 / 0.35) / rgb(0 0 0 / 0.55)"),
        ("series_1", "#2f9fb8"),
        ("series_2", "#bd831f"),
        ("series_3", "#9270d4"),
        ("series_4", "#ac4e87"),
        ("series_dash_1", "none"),
        ("series_dash_2", "8 3"),
        ("series_dash_3", "2 2.5"),
        ("series_dash_4", "8 3 2 3"),
        (
            "shadow_pop",
            "0 1px 2px rgb(16 24 32 / 0.08) / rgb(0 0 0 / 0.5), 0 18px 40px -22px rgb(16 24 32 / 0.35) / rgb(0 0 0 / 0.9)",
        ),
        ("size_big", "26px"),
        ("size_body", "14px"),
        ("size_caps", "10.5px"),
        ("size_detail", "12.5px"),
        ("size_gauge", "17px"),
        ("size_glyph", "15px"),
        ("size_head", "14px"),
        ("size_note", "11.5px"),
        ("size_small", "11px"),
        ("size_text", "12px"),
        ("space_1", "2px"),
        ("space_2", "4px"),
        ("space_3", "6px"),
        ("space_4", "8px"),
        ("space_5", "10px"),
        ("space_6", "12px"),
        ("space_7", "14px"),
        ("space_8", "16px"),
        ("target", "24px"),
        ("warn", "#8a5b00 / #d9a441"),
        ("z_dialog", "41"),
        ("z_overlay", "40"),
        ("z_popover", "20"),
        ("z_readout", "2"),
        ("z_skip", "30"),
        ("z_toast", "50"),
    ];

    /// [`TOKENS`] by name.
    fn root_tokens() -> BTreeMap<String, String> {
        TOKENS
            .iter()
            .map(|(name, value)| ((*name).to_owned(), (*value).to_owned()))
            .collect()
    }

    fn hex(colour: Color32) -> String {
        format!("#{:02x}{:02x}{:02x}", colour.r(), colour.g(), colour.b())
    }

    /// `rgb(r g b / a)`, with the alpha as a fraction: as few decimals as
    /// give back the byte.
    fn rgb([r, g, b, a]: [u8; 4]) -> String {
        let alpha = (1..=3)
            .map(|places| format!("{:.*}", places, f32::from(a) / 255.0))
            .find(|written| {
                let back: f32 = written.parse().expect("a number");
                ((back * 255.0).round() - f32::from(a)).abs() < 0.5
            })
            .expect("three places give any byte back");
        let alpha = alpha.trim_end_matches('0').trim_end_matches('.');
        format!("rgb({r} {g} {b} / {alpha})")
    }

    fn px(value: f32) -> String {
        format!("{value}px")
    }

    fn shadow(light: Shadow, dark: Shadow) -> String {
        format!(
            "{} {} {} {}{} / {}",
            if light.x == 0 {
                "0".to_owned()
            } else {
                px(f32::from(light.x))
            },
            px(f32::from(light.y)),
            px(f32::from(light.blur)),
            if light.spread == 0 {
                String::new()
            } else {
                format!("{} ", px(f32::from(light.spread)))
            },
            rgb(light.colour),
            rgb(dark.colour),
        )
    }

    /// Every token, as this file holds it.
    fn ours() -> BTreeMap<String, String> {
        let pair = |light: Color32, dark: Color32| format!("{} / {}", hex(light), hex(dark));
        let (l, d) = (&LIGHT, &DARK);
        let mut tokens: BTreeMap<String, String> = [
            ("bg", pair(l.bg, d.bg)),
            ("bg_panel", pair(l.bg_panel, d.bg_panel)),
            ("bg_sunken", pair(l.bg_sunken, d.bg_sunken)),
            ("bg_row", pair(l.bg_row, d.bg_row)),
            ("bg_row_hot", pair(l.bg_row_hot, d.bg_row_hot)),
            ("line", pair(l.line, d.line)),
            ("line_soft", pair(l.line_soft, d.line_soft)),
            ("rule", pair(l.rule, d.rule)),
            ("rule_soft", pair(l.rule_soft, d.rule_soft)),
            ("line_strong", pair(l.line_strong, d.line_strong)),
            ("ink", pair(l.ink, d.ink)),
            ("ink_dim", pair(l.ink_dim, d.ink_dim)),
            ("ink_faint", pair(l.ink_faint, d.ink_faint)),
            ("accent", pair(l.accent, d.accent)),
            ("good", pair(l.good, d.good)),
            ("warn", pair(l.warn, d.warn)),
            ("bad", pair(l.bad, d.bad)),
            ("scrim", format!("{} / {}", rgb(l.scrim), rgb(d.scrim))),
            (
                "shadow_pop",
                format!(
                    "{}, {}",
                    shadow(l.shadow_pop[0], d.shadow_pop[0]),
                    shadow(l.shadow_pop[1], d.shadow_pop[1])
                ),
            ),
            ("size_caps", px(size::CAPS)),
            ("size_small", px(size::SMALL)),
            ("size_note", px(size::NOTE)),
            ("size_text", px(size::TEXT)),
            ("size_detail", px(size::DETAIL)),
            ("size_body", px(size::BODY)),
            ("size_head", px(size::HEAD)),
            ("size_glyph", px(size::GLYPH)),
            ("size_gauge", px(size::GAUGE)),
            ("size_big", px(size::BIG)),
            ("radius", px(RADIUS)),
            ("gap", px(GAP)),
            ("page_width", px(PAGE_WIDTH)),
            ("page_width_wide", px(PAGE_WIDTH_WIDE)),
            ("dur", format!("{}ms", DUR.as_millis())),
            ("ease", "ease-out".to_owned()),
            ("target", px(TARGET)),
            ("z_readout", z::READOUT.to_string()),
            ("z_popover", z::POPOVER.to_string()),
            ("z_skip", z::SKIP.to_string()),
            ("z_overlay", z::OVERLAY.to_string()),
            ("z_dialog", z::DIALOG.to_string()),
            ("z_toast", z::TOAST.to_string()),
        ]
        .into_iter()
        .map(|(name, value)| (name.to_owned(), value))
        .collect();
        for (index, colour) in SERIES.iter().enumerate() {
            tokens.insert(format!("series_{}", index + 1), hex(*colour));
        }
        for (index, dash) in SERIES_DASH.iter().enumerate() {
            let written = if dash.is_empty() {
                "none".to_owned()
            } else {
                dash.iter()
                    .map(f32::to_string)
                    .collect::<Vec<_>>()
                    .join(" ")
            };
            tokens.insert(format!("series_dash_{}", index + 1), written);
        }
        for (index, step) in SPACE.iter().enumerate() {
            tokens.insert(format!("space_{}", index + 1), px(*step));
        }
        tokens
    }

    #[test]
    fn every_token_is_here_with_its_value() {
        let theirs = root_tokens();
        let ours = ours();
        assert_eq!(theirs.len(), TOKENS.len(), "a property listed twice");
        for (name, value) in &theirs {
            assert_eq!(ours.get(name), Some(value), "{name} differs or is missing");
        }
        for name in ours.keys() {
            assert!(theirs.contains_key(name), "{name} is not in the table");
        }
    }

    /// The body's text stands at a line height of 1.45.
    #[test]
    fn the_body_s_line_height_is_1_45() {
        assert_eq!(LINE_HEIGHT.to_string(), "1.45");
    }

    /// The spacing steps are eight, each a length in points, ascending; the
    /// type steps hold the four of ADR-0072, each a length of its own; and
    /// the motion has a duration and an easing.
    #[test]
    fn the_steps_of_type_and_space_stand_as_set() {
        assert_eq!(SPACE.len(), 8);
        assert!(SPACE.windows(2).all(|pair| pair[0] < pair[1]), "{SPACE:?}");
        assert!(SPACE.iter().all(|step| *step > 0.0));
        let named = TOKENS
            .iter()
            .filter(|(name, _)| name.starts_with("size_"))
            .map(|(name, _)| *name)
            .collect::<Vec<_>>();
        for four in ["size_caps", "size_small", "size_note", "size_text"] {
            assert!(named.contains(&four), "{four}");
        }
        assert!(
            [size::CAPS, size::SMALL, size::NOTE, size::TEXT]
                .windows(2)
                .all(|pair| pair[0] < pair[1])
        );
        assert!(DUR > Duration::ZERO);
        assert_eq!(EASE_OUT.len(), 4);
    }

    /// The advance of each figure, in points.
    fn figures(font: &FontId) -> Vec<f32> {
        let ctx = egui::Context::default();
        ctx.set_fonts(fonts());
        // Fonts are loaded at the start of a pass; the atlas it made is
        // nothing to upload here.
        ctx.run_ui(RawInput::default(), |_| {})
            .textures_delta
            .clear();
        ctx.fonts_mut(|fonts| {
            ('0'..='9')
                .map(|figure| fonts.glyph_width(font, figure))
                .collect()
        })
    }

    /// egui shapes text without OpenType features (`shape_text` in epaint
    /// 0.38, `ShapeOptions::new()`), so tabular figures (`tnum`) cannot be
    /// asked for the readings - and Segoe UI Variable's own "1" is
    /// narrower than its other figures. Measured on 2026-10-29: 5.30 against
    /// 7.55 points at 14.
    #[test]
    fn segoe_ui_variables_own_one_is_narrower_than_its_other_figures() {
        let widths = figures(&body(size::BODY));
        let zero = widths[0];
        assert!(zero > 0.0, "the font was read");
        for (figure, width) in widths.iter().enumerate() {
            if figure == 1 {
                assert!(*width < zero - 1.0, "{widths:?}");
            } else {
                assert!((width - zero).abs() < 0.01, "{widths:?}");
            }
        }
    }

    /// The names of a family's faces, in their order.
    fn family(fonts: &FontDefinitions, family: &FontFamily) -> Vec<String> {
        fonts.families.get(family).cloned().unwrap_or_default()
    }

    /// The system's fonts folder, read as `fonts` reads it, but for `missing`.
    fn reading_all_but(missing: &'static [&'static str]) -> impl Fn(&str) -> Option<Vec<u8>> {
        let folder = std::env::var("WINDIR").unwrap_or_else(|_| String::from("C:\\Windows"));
        move |file: &str| {
            if missing.contains(&file) {
                return None;
            }
            std::fs::read(std::path::Path::new(&folder).join("Fonts").join(file)).ok()
        }
    }

    /// Windows 10: no Segoe UI Variable and no Cascadia Mono. Every
    /// family begins with a face Windows 10 ships - Segoe UI at its three
    /// weights, Consolas - and text is drawn with it, not in the symbol
    /// font.
    #[test]
    fn without_the_windows_11_faces_every_family_begins_with_one_windows_10_ships() {
        let fonts = fonts_from(reading_all_but(&["SegUIVar.ttf", "CascadiaMono.ttf"]));
        let first = |name: FontFamily| family(&fonts, &name).first().cloned();
        assert_eq!(first(FontFamily::Proportional).as_deref(), Some("segoe-ui"));
        assert_eq!(
            first(FontFamily::Name(SEMIBOLD.into())).as_deref(),
            Some("segoe-ui-semibold")
        );
        assert_eq!(
            first(FontFamily::Name(BOLD.into())).as_deref(),
            Some("segoe-ui-bold")
        );
        assert_eq!(first(FontFamily::Monospace).as_deref(), Some("consolas"));

        let ctx = egui::Context::default();
        ctx.set_fonts(fonts);
        ctx.run_ui(RawInput::default(), |_| {})
            .textures_delta
            .clear();
        let (regular, heavy, mono) = ctx.fonts_mut(|fonts| {
            (
                fonts.glyph_width(&body(size::BODY), '0'),
                fonts.glyph_width(&semibold(size::BODY), 'W'),
                [
                    fonts.glyph_width(&mono(size::BODY), '1'),
                    fonts.glyph_width(&mono(size::BODY), 'W'),
                ],
            )
        });
        assert!(regular > 0.0 && heavy > 0.0, "{regular} {heavy}");
        assert!(
            (mono[0] - mono[1]).abs() < 0.01,
            "a monospaced face: {mono:?}"
        );
    }

    /// Where Segoe UI Variable and Cascadia Mono are read, nothing stands in
    /// beside them: the families are the faces they always were, in their
    /// order, and the window draws as its kept pictures hold.
    #[test]
    fn where_the_first_choices_are_read_nothing_stands_in_beside_them() {
        let fonts = fonts_from(|_| Some(Vec::new()));
        let mut loaded: Vec<&str> = fonts.font_data.keys().map(String::as_str).collect();
        loaded.sort_unstable();
        assert_eq!(
            loaded,
            [
                "cascadia",
                "segoe",
                "segoe-bold",
                "segoe-semibold",
                "symbol"
            ]
        );
        assert_eq!(
            family(&fonts, &FontFamily::Proportional),
            [
                "segoe",
                "segoe-semibold",
                "segoe-bold",
                "symbol",
                "cascadia"
            ]
        );
        assert_eq!(
            family(&fonts, &FontFamily::Monospace),
            [
                "cascadia",
                "segoe",
                "segoe-semibold",
                "segoe-bold",
                "symbol"
            ]
        );
    }

    /// With no font read at all every family is there and empty, and a
    /// frame with text is laid out without a panic - nothing is drawn of
    /// it, which no font shipped with the program could change short of
    /// embedding one.
    #[test]
    fn with_no_font_at_all_a_frame_is_still_laid_out() {
        let fonts = fonts_from(|_| None);
        assert!(fonts.font_data.is_empty());
        let ctx = egui::Context::default();
        ctx.set_fonts(fonts);
        ctx.run_ui(RawInput::default(), |ui| {
            ui.label("Übersicht 42 °C");
        })
        .textures_delta
        .clear();
    }

    /// Weight 600 is drawn wider than 400: the coordinate reaches the font.
    #[test]
    fn the_semibold_family_is_wider_than_the_regular_one() {
        let regular = figures(&body(size::BODY))[0];
        let bold = figures(&semibold(size::BODY))[0];
        assert!(bold > regular, "400: {regular}, 600: {bold}");
    }

    /// A mix comes out as measured: the side bar's current entry, 18 % of
    /// `accent` in `bg_panel` mixed in Oklab, measured on 2026-10-30.
    #[test]
    fn colours_are_mixed_as_measured() {
        assert_eq!(hex(mix_oklab(DARK.accent, 0.18, DARK.bg_panel)), "#203138");
        assert_eq!(
            hex(mix_oklab(LIGHT.accent, 0.18, LIGHT.bg_panel)),
            "#d7e6e9"
        );
        assert_eq!(
            hex(mix_srgb(
                Color32::from_rgb(200, 100, 0),
                0.25,
                Color32::BLACK
            )),
            "#321900"
        );
    }

    /// The text is drawn at the font's default optical size, 10.5, at every
    /// size.
    ///
    /// Measured on 2026-10-30, a line of the frame's words at weight 400:
    /// 278.906 px wide at 12 px and 604.297 at 26 for "Segoe UI Variable
    /// Text" as the named instance it is, whatever the optical size asked;
    /// "Segoe UI Variable Display", the instance at `opsz` 36, was 604.031 at
    /// 26 px. egui at the default comes to those widths within a tenth of a
    /// pixel, and at `opsz` 36 to the Display's - so the axis does move the
    /// advances, and leaving it at its default is what matches.
    #[test]
    fn the_text_is_drawn_at_the_default_optical_size() {
        let ctx = egui::Context::default();
        ctx.set_fonts(fonts());
        ctx.run_ui(RawInput::default(), |_| {})
            .textures_delta
            .clear();
        let width = |size: f32, opsz: Option<f32>| {
            let coords = opsz.map_or_else(VariationCoords::default, |opsz| {
                VariationCoords::new([(b"opsz", opsz)])
            });
            let job = egui::text::LayoutJob::single_section(
                "Prozessor Arbeitsspeicher 4 von 5 geregelt Übersicht".to_owned(),
                egui::TextFormat {
                    font_id: body(size),
                    coords,
                    ..egui::TextFormat::default()
                },
            );
            ctx.fonts_mut(|fonts| fonts.layout_job(job)).size().x
        };
        assert!(
            (width(12.0, None) - 278.906).abs() < 0.1,
            "{}",
            width(12.0, None)
        );
        assert!(
            (width(26.0, None) - 604.297).abs() < 0.1,
            "{}",
            width(26.0, None)
        );
        assert!(
            (width(26.0, Some(36.0)) - 604.031).abs() < 0.1,
            "{}",
            width(26.0, Some(36.0))
        );
    }

    /// Cascadia Mono's figures are of one width, as every glyph of it is.
    #[test]
    fn cascadia_monos_figures_are_of_one_width() {
        let widths = figures(&mono(size::TEXT));
        assert!(
            widths.iter().all(|width| (width - widths[0]).abs() < 0.01),
            "{widths:?}"
        );
    }

    /// WCAG 2.2's contrast ratio of two opaque colours.
    fn contrast(a: Color32, b: Color32) -> f32 {
        let luminance = |colour: Color32| {
            0.2126 * linear(colour.r()) + 0.7152 * linear(colour.g()) + 0.0722 * linear(colour.b())
        };
        let (a, b) = (luminance(a), luminance(b));
        (a.max(b) + 0.05) / (a.min(b) + 0.05)
    }

    /// The tokens in a contrast theme (measured on 2026-11-02): every ground
    /// `Canvas`, every text and line `CanvasText`, no shadow, the series
    /// alternating `CanvasText` and `Highlight`.
    #[test]
    fn a_contrast_theme_puts_the_tokens_on_the_system_s_colours() {
        for system in [CONTRAST_BLACK, CONTRAST_WHITE] {
            let palette = forced(system);
            for ground in [
                palette.bg,
                palette.bg_panel,
                palette.bg_sunken,
                palette.bg_row,
                palette.bg_row_hot,
            ] {
                assert_eq!(ground, system.canvas);
            }
            for ink in [
                palette.ink,
                palette.ink_dim,
                palette.ink_faint,
                palette.line,
                palette.line_soft,
                palette.rule,
                palette.rule_soft,
                palette.line_strong,
                palette.accent,
                palette.good,
                palette.warn,
                palette.bad,
            ] {
                assert_eq!(ink, system.canvas_text);
            }
            assert_eq!(
                palette.series,
                [
                    system.canvas_text,
                    system.highlight,
                    system.canvas_text,
                    system.highlight
                ]
            );
            assert!(palette.shadow_pop.iter().all(|layer| layer.colour[3] == 0));
            assert_eq!(
                &palette.scrim[..3],
                &[system.canvas.r(), system.canvas.g(), system.canvas.b()]
            );
            assert_eq!(palette.forced, Some(system));
        }
    }

    /// The ADR's criterion, held for both of the emulation's palettes:
    /// text and lines stand apart from every ground, and so do the focus
    /// ring, a mark and what is secondary - at WCAG's 4.5:1 for text and
    /// 3:1 for the rest.
    #[test]
    fn in_a_contrast_theme_text_lines_and_focus_stay_visible() {
        for system in [CONTRAST_BLACK, CONTRAST_WHITE] {
            let palette = forced(system);
            assert!(contrast(palette.ink, palette.bg) >= 4.5);
            assert!(contrast(palette.link(palette.ink), palette.bg) >= 4.5);
            assert!(contrast(palette.secondary(palette.ink), palette.bg) >= 4.5);
            assert!(contrast(palette.line, palette.bg) >= 3.0);
            assert!(contrast(palette.focus(), palette.bg) >= 3.0);
            assert!(contrast(palette.mark(palette.warn), palette.bg) >= 3.0);
            // A mark tells itself from a reading's bar.
            assert_ne!(palette.mark(palette.warn), palette.series[0]);
        }
    }

    /// Outside a contrast theme the helpers hand back the colour they were
    /// given, the ring is the accent and the theme says whether it is dark.
    #[test]
    fn the_helpers_change_nothing_without_a_contrast_theme() {
        for palette in [DARK, LIGHT] {
            assert_eq!(palette.focus(), palette.accent);
            assert_eq!(palette.link(palette.ink), palette.ink);
            assert_eq!(palette.secondary(palette.rule), palette.rule);
            assert_eq!(palette.mark(palette.warn), palette.warn);
            assert_eq!(palette.series, SERIES);
        }
        assert!(DARK.is_dark());
        assert!(!LIGHT.is_dark());
        assert!(forced(CONTRAST_BLACK).is_dark());
        assert!(!forced(CONTRAST_WHITE).is_dark());
        let black = forced(CONTRAST_BLACK);
        assert_eq!(black.focus(), CONTRAST_BLACK.highlight);
        assert_eq!(black.link(black.ink), CONTRAST_BLACK.link_text);
        assert_eq!(black.secondary(black.rule), CONTRAST_BLACK.gray_text);
        assert_eq!(black.mark(black.warn), CONTRAST_BLACK.highlight);
    }

    /// The colours Windows reports reach the palette by their names.
    #[test]
    fn the_system_s_colours_are_taken_by_their_names() {
        let reported = hwcockpit_platform::desktop::appearance::ContrastColours {
            canvas: [0, 0, 0],
            canvas_text: [255, 255, 255],
            link_text: [128, 128, 255],
            gray_text: [166, 166, 166],
            highlight: [214, 180, 253],
            highlight_text: [43, 43, 43],
            button_face: [32, 32, 32],
            button_text: [255, 238, 50],
        };
        let system = System::of(reported);
        assert_eq!(system.link_text, Color32::from_rgb(128, 128, 255));
        assert_eq!(system.button_text, Color32::from_rgb(255, 238, 50));
        assert_eq!(system.highlight_text, Color32::from_rgb(43, 43, 43));
        assert!(system.dark());
    }

    /// What is fixed is not asked of Windows: both fixed, the answer is
    /// theirs whatever this machine is set to.
    #[test]
    fn what_is_fixed_stands_whatever_windows_says() {
        let fixed = Fixed {
            contrast: Held::Fixed(Some(CONTRAST_WHITE)),
            still: Held::Fixed(true),
        };
        assert_eq!(
            fixed.asked(),
            Asked {
                contrast: Some(CONTRAST_WHITE),
                still: true
            }
        );
        let fixed = Fixed {
            contrast: Held::Fixed(None),
            still: Held::Fixed(false),
        };
        assert_eq!(fixed.asked(), Asked::default());
    }

    /// A context told to hold still runs a transition in no time.
    #[test]
    fn a_still_window_runs_its_transitions_in_no_time() {
        let ctx = egui::Context::default();
        assert!(!still(&ctx));
        assert_eq!(lasting(&ctx, DUR), DUR);
        hold_still(&ctx, true);
        assert!(still(&ctx));
        assert_eq!(lasting(&ctx, DUR), Duration::ZERO);
    }

    /// Every module that draws something of its own while a contrast theme
    /// forces the colours, with how many such things it draws: where the
    /// module is this one, it asks for what the tokens of [`forced`] give by
    /// themselves - a state's dot, a reading's fill, a hairline in
    /// `CanvasText`.
    const FORCED: &[(&str, usize)] = &[
        ("charts/arc.rs", 1),
        ("charts/hour_chart.rs", 4),
        ("charts/output.rs", 1),
        ("charts/ring.rs", 3),
        ("charts/ring_chart.rs", 1),
        ("components/program_list.rs", 1),
        ("look.rs", 8),
        ("pages/control/cards.rs", 1),
        ("pages/curve_editor/curve_plot.rs", 1),
        ("pages/curve_editor/curve_surface.rs", 1),
        ("pages/graphics/engines.rs", 2),
        ("pages/memory/state.rs", 3),
        ("pages/network/parts.rs", 3),
        ("pages/overview/graphics.rs", 1),
        ("pages/overview/processor.rs", 1),
        ("pages/processor/band.rs", 1),
        ("pages/processor/group.rs", 2),
        ("pages/storage/health.rs", 1),
        ("pages/storage/moved.rs", 1),
        ("pages/storage/rows.rs", 2),
        ("shell/focus.rs", 1),
        ("shell/start.rs", 1),
    ];

    /// The source of one of this crate's modules, by its path under `src`.
    fn module(path: &str) -> String {
        let here = std::path::Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/src"));
        std::fs::read_to_string(here.join(path)).unwrap_or_else(|_| panic!("{path}"))
    }

    /// Each of them asks for the contrast theme: it names the system's
    /// colours, the palette's helpers for the mode or its own test of it.
    #[test]
    fn every_module_that_draws_in_a_contrast_theme_asks_for_it() {
        assert_eq!(
            FORCED.iter().map(|(_, count)| count).sum::<usize>(),
            41,
            "the things drawn in a contrast theme of their own"
        );
        let mut paths: Vec<&str> = FORCED.iter().map(|(path, _)| *path).collect();
        paths.sort_unstable();
        paths.dedup();
        assert_eq!(paths.len(), FORCED.len(), "a module listed twice");
        for (path, _) in FORCED {
            let source = module(path);
            assert!(
                [
                    "forced",
                    "system.",
                    "secondary(",
                    "mark(",
                    "link(",
                    "track_edge(",
                    "lifted(",
                ]
                .iter()
                .any(|asks| source.contains(asks)),
                "{path}"
            );
        }
    }

    /// Where the window holds still while Windows' animation effects are
    /// off: [`lasting`] for every transition, which the chevrons of the
    /// outputs' rows and the graphics' engines turn by; the sensors' tree
    /// turns its own; the toasts leave out their slide; the start screen its
    /// fade, pulse and bar.
    #[test]
    fn every_module_that_moves_holds_still_when_asked() {
        for path in [
            "look.rs",
            "pages/sensors/tree_grid.rs",
            "shell/toast_stack.rs",
            "shell/start.rs",
        ] {
            let source = module(path);
            assert!(
                source.contains("still") || source.contains("turned"),
                "{path}"
            );
        }
    }

    /// The controls drawn in the system's
    /// scheme keep the colours each component wrote out for itself - read
    /// off the pictures -, the dark theme's dark and the light theme's
    /// light, and a contrast theme takes the scheme its ground is in, as
    /// the components asked it of `is_dark`.
    #[test]
    fn the_controls_keep_the_colours_read_off_the_pictures() {
        let rgb = Color32::from_rgb;
        let dark = DARK.controls;
        assert_eq!(
            [dark.field, dark.edge, dark.mark, dark.field_ink, dark.check],
            [
                rgb(0x3b, 0x3b, 0x3b),
                rgb(0x85, 0x85, 0x85),
                rgb(0x3b, 0x3b, 0x3b),
                Color32::WHITE,
                rgb(0x99, 0xc8, 0xff)
            ]
        );
        assert_eq!(
            [dark.field_off, dark.edge_off],
            [rgb(0x3b, 0x3b, 0x3b), rgb(0x68, 0x68, 0x68)]
        );
        assert_eq!(
            [
                dark.track,
                dark.track_edge,
                dark.track_filled,
                dark.progress_edge
            ],
            [
                rgb(0x3b, 0x3b, 0x3b),
                rgb(0x85, 0x85, 0x85),
                rgb(0x85, 0x85, 0x85),
                rgb(0x5f, 0x5f, 0x5f)
            ]
        );
        assert_eq!(
            dark.spin,
            [
                rgb(0x2c, 0x2c, 0x2c),
                rgb(0x9f, 0x9f, 0x9f),
                rgb(0xd1, 0xd1, 0xd1)
            ]
        );
        let light = LIGHT.controls;
        assert_eq!(
            [
                light.field,
                light.edge,
                light.mark,
                light.field_ink,
                light.check
            ],
            [
                Color32::WHITE,
                rgb(0x76, 0x76, 0x76),
                Color32::WHITE,
                Color32::BLACK,
                rgb(0x00, 0x75, 0xff)
            ]
        );
        assert_eq!(
            [light.field_off, light.edge_off],
            [rgb(0xf8, 0xf8, 0xf8), rgb(0xcd, 0xcd, 0xcd)]
        );
        assert_eq!(
            [
                light.track,
                light.track_edge,
                light.track_filled,
                light.progress_edge
            ],
            [
                rgb(0xef, 0xef, 0xef),
                rgb(0xb2, 0xb2, 0xb2),
                rgb(0x40, 0x76, 0x7f),
                rgb(0xb2, 0xb2, 0xb2)
            ]
        );
        assert_eq!(
            light.spin,
            [
                rgb(0xfc, 0xfc, 0xfc),
                rgb(0x8b, 0x8b, 0x8b),
                rgb(0x63, 0x63, 0x63)
            ]
        );
        // The scheme is the one `is_dark` names, in every palette there is.
        for palette in [DARK, LIGHT, forced(CONTRAST_BLACK), forced(CONTRAST_WHITE)] {
            assert_eq!(palette.controls, controls(palette.is_dark()), "{palette:?}");
        }
        assert_eq!(forced(CONTRAST_BLACK).controls, DARK_CONTROLS);
        assert_eq!(forced(CONTRAST_WHITE).controls, LIGHT_CONTROLS);
    }

    /// A chevron begins on its closed points and ends on the open ones;
    /// half way its tip is turned an eighth about the middle and moved half
    /// of the way to where the measured points stand.
    #[test]
    fn a_chevron_turns_from_its_closed_points_to_its_open_ones() {
        let closed = [
            egui::pos2(0.0, -4.0),
            egui::pos2(6.0, 0.0),
            egui::pos2(0.0, 4.0),
        ];
        let open = [
            egui::pos2(0.0, -2.0),
            egui::pos2(8.0, -2.0),
            egui::pos2(4.0, 4.0),
        ];
        let centre = egui::pos2(3.0, 0.0);
        assert_eq!(turning(&closed, &open, centre, 0.0), closed.to_vec());
        for (got, want) in turning(&closed, &open, centre, 1.0).iter().zip(open) {
            assert!((*got - want).length() < 1e-4, "{got:?} {want:?}");
        }
        let half = turning(&closed, &open, centre, 0.5)[1];
        let eighth = 0.5_f32.sqrt();
        let turned = egui::pos2(3.0 + 3.0 * eighth, 3.0 * eighth);
        let whole = egui::pos2(3.0, 3.0);
        let want = turned + (open[1] - whole) * 0.5;
        assert!((half - want).length() < 1e-4, "{half:?} {want:?}");
    }
}
