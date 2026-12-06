// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The button that installs the kernel driver, beside the warning that it
//! is missing or too old (ADR-0013, F-046).
//!
//! The overview's card of the system state (`pages/overview/state.rs`),
//! step 1 of the setup (`pages/setup_wizard/hardware.rs`) and the header's
//! list of what is wrong (`shell/messages.rs`) draw it beside the driver's
//! warning. What it says depends on
//! the warning: "Treiber installieren" where the service found no driver it
//! could load, "Treiber erneuern" where it found one older than it uses.
//! Both run the same command (`control::Control::install_driver`).
//!
//! Where the press stands is the window's (`installing.rs`): one press is
//! one prompt of Windows, whichever place it was made at, and every button
//! rests while it runs. What came of it is said under the button that was
//! pressed.
//!
//! Laid out as a column set to the end - the button (a bar button with the
//! shield, 6 px between the two, measured 27.39 high), 2 px under it the
//! line that says Windows will ask, in the faint ink at `size::SMALL` and
//! set to the end, and once a press has ended what came of it across the
//! whole column, 4 px under that line, in the ink of a remark where it is
//! quiet and with the warning's glyph where it is not. Measured in the mock
//! under `--mock-driver=outdated` on 2026-11-02: the column 233.91 wide - the
//! line's width -, the button 126.94 by 27.39 at its end, the line 2 under
//! it.

use egui::{CursorIcon, Id, Pos2, Rect, Sense, Stroke, StrokeKind, Ui, pos2, vec2};

use crate::components::bar_button;
use crate::installing::{Installing, Outcome, Place};
use crate::look::{Palette, SPACE, size};
use crate::shell::access::Told;
use crate::shell::focus::{Ring, activated};
use crate::shell::icons::{self, Icon};
use crate::shell::text::{Face, Text, baseline_in, line_height, wrapped};
use crate::shell::{State, radius, snapped};
use crate::words::Words;

/// The gap between the button, the line under it and what came of it
/// (2 px), and what the last adds above itself once it says something
/// (4 px).
const GAP: f32 = SPACE[0];
const TOLD: f32 = SPACE[1];

/// The button's padding beside its word (10 px) and above it (4 px), and
/// the gap between the shield and the word (6 px).
const PAD_X: f32 = SPACE[4];
const PAD_Y: f32 = SPACE[1];
const SHIELD_GAP: f32 = SPACE[2];

/// The glyphs: the shield in the button and the warning before what came
/// of a press, each 1em of the text's 12 px.
const GLYPH: f32 = size::TEXT;

/// Whether the button stands beside a warning: the driver missing, too old, its library
/// not PawnIO's publisher's (ADR-0234) or older than this build loads (ADR-0269) - in
/// each, installing PawnIO again is what helps. Not beside a driver too new for this
/// build (`driver_too_new`), nor beside a library signed with a certificate this build
/// does not know yet (`driver_certificate_new`, ADR-0269): the PawnIO there is newer than
/// the one HardwareCockpit carries, and what helps is a newer HardwareCockpit.
pub(crate) fn offered_for(code: &str) -> bool {
    matches!(
        code,
        "driver_unavailable" | "driver_outdated" | "driver_untrusted" | "driver_library_outdated"
    )
}

/// The button's word for the warning beside it and where a press stands
/// (`label`, `DRIVER_INSTALLING`): "Treiber erneuern" beside what is older
/// than this build uses - the package, or its library (ADR-0269).
fn word(code: &str, busy: bool, words: &dyn Words) -> &'static str {
    if busy {
        words.driver_installing()
    } else if matches!(code, "driver_outdated" | "driver_library_outdated") {
        words.driver_renew()
    } else {
        words.driver_install()
    }
}

/// What came of the last press made here, in words (`outcome`).
fn said(outcome: Outcome, words: &dyn Words) -> String {
    match outcome {
        Outcome::Installed => words.driver_installed().to_owned(),
        Outcome::Reboot => words.driver_reboot().to_owned(),
        Outcome::Refused(code) => words.driver_install_refusal(&code.to_string()),
    }
}

/// How far the button's baseline lies under its top, which is where a row
/// set on the baseline puts the sentence beside it: the shield is the
/// button's first item, and a glyph in a row has its baseline at its
/// foot - 1 of edge, 4 px, the shield in the middle of the line.
pub(crate) fn baseline() -> f32 {
    let line = line_height(size::TEXT);
    1.0 + PAD_Y + (line - GLYPH) / 2.0 + GLYPH
}

/// The button, the line and what came of a press, laid out for a width.
pub(crate) struct DriverInstall {
    word: &'static str,
    busy: bool,
    asks: Vec<Text>,
    outcome: Option<(bool, Vec<Text>)>,
}

impl DriverInstall {
    /// The parts for the warning `code` at the place `at`, as the window's
    /// one store stands; `width` is what the row leaves the column at most.
    pub(crate) fn new(
        painter: &egui::Painter,
        code: &str,
        at: Place,
        width: f32,
        palette: &Palette,
        words: &dyn Words,
        installing: &Installing,
    ) -> Self {
        let busy = installing.busy();
        let asks = wrapped(
            painter,
            words.driver_install_asks(),
            Face::Body,
            size::SMALL,
            palette.ink_faint,
            width,
            0.0,
        );
        let outcome = installing.said(at).map(|outcome| {
            let quiet = outcome.quiet();
            let text = said(outcome, words);
            let ink = if quiet { palette.ink_dim } else { palette.ink };
            let lines = if quiet {
                wrapped(painter, &text, Face::Body, size::TEXT, ink, width, 0.0)
            } else {
                // The glyph and a space before the words, in the first line.
                wrapped(
                    painter,
                    &format!(" {text}"),
                    Face::Body,
                    size::TEXT,
                    ink,
                    width,
                    GLYPH,
                )
            };
            (quiet, lines)
        });
        Self {
            word: word(code, busy, words),
            busy,
            asks,
            outcome,
        }
    }

    /// How wide the button stands.
    fn button_width(&self, painter: &egui::Painter) -> f32 {
        bar_button::width(painter, self.word) + GLYPH + SHIELD_GAP
    }

    /// How wide the column stands at most, every line on one: what a row
    /// beside a sentence makes room for - the button,
    /// the line under it, and what came of a press at `at`, which is as wide
    /// as its sentence and so takes a line of its own.
    pub(crate) fn natural_width(
        painter: &egui::Painter,
        code: &str,
        at: Place,
        palette: &Palette,
        words: &dyn Words,
        installing: &Installing,
    ) -> f32 {
        let wide = Self::new(painter, code, at, f32::INFINITY, palette, words, installing);
        let mut widest = wide.button_width(painter);
        for line in &wide.asks {
            widest = widest.max(line.width());
        }
        if let Some((quiet, lines)) = &wide.outcome {
            let glyph = if *quiet { 0.0 } else { GLYPH };
            for line in lines {
                widest = widest.max(glyph + line.width());
            }
        }
        widest
    }

    /// How tall the column stands.
    pub(crate) fn height(&self) -> f32 {
        #[expect(clippy::cast_precision_loss, reason = "a line or two")]
        let asks = line_height(size::SMALL) * self.asks.len() as f32;
        let told = self.outcome.as_ref().map_or(0.0, |(_, lines)| {
            #[expect(clippy::cast_precision_loss, reason = "a few lines")]
            let said = line_height(size::TEXT) * lines.len() as f32;
            GAP + TOLD + said
        });
        bar_button::height() + GAP + asks + told
    }

    /// Draws the column `width` wide from `at`, set to its end; says whether
    /// the button was pressed - the store has the press refused while one
    /// runs.
    #[expect(
        clippy::too_many_arguments,
        reason = "the column, where it stands and the frame's state"
    )]
    pub(crate) fn show(
        &self,
        ui: &Ui,
        id: Id,
        at: Pos2,
        width: f32,
        place: Place,
        palette: &Palette,
        state: &mut State,
    ) -> bool {
        let painter = ui.painter();
        let end = at.x + width;
        let wide = self.button_width(painter);
        let rect = Rect::from_min_size(pos2(end - wide, at.y), vec2(wide, bar_button::height()));
        let response = ui
            .interact(rect, id, Sense::click())
            .on_hover_cursor(if self.busy {
                CursorIcon::Progress
            } else {
                CursorIcon::PointingHand
            });
        // Refused while it waits, not switched off: it keeps the keyboard
        // that pressed it.
        state.focus.stop(ui, &response, Ring::around(rect, 4.0));
        Told::button(self.word)
            .disabled(self.busy)
            .on(ui, &response);
        let hot = response.hovered() && !self.busy;
        let (fill, ink) = if hot {
            (palette.bg_row_hot, palette.ink)
        } else {
            (palette.bg_row, palette.ink_dim)
        };
        let boxed = snapped(ui, rect);
        painter.rect_filled(boxed, radius(4.0), fill);
        painter.rect_stroke(
            boxed,
            radius(4.0),
            Stroke::new(1.0, palette.line),
            StrokeKind::Inside,
        );
        let line = line_height(size::TEXT);
        let inside = pos2(rect.min.x + 1.0 + PAD_X, rect.min.y + 1.0 + PAD_Y);
        // The glyph in the ink of the button.
        icons::paint(
            ui,
            Icon::Shield,
            Rect::from_min_size(
                pos2(inside.x, inside.y + (line - GLYPH) / 2.0),
                vec2(GLYPH, GLYPH),
            ),
            ink,
        );
        Text::new(painter, self.word, Face::Body, size::TEXT, 0.0, ink).paint_in_line(
            painter,
            pos2(inside.x + GLYPH + SHIELD_GAP, inside.y),
            line,
        );
        let mut y = rect.max.y + GAP;
        let small = line_height(size::SMALL);
        for text in &self.asks {
            text.paint_in_line(painter, pos2(end - text.width(), y), small);
            y += small;
        }
        // What came of it, in a status region that stands from the first
        // frame, empty, so that what arrives in it is read out as a status.
        let said = self
            .outcome
            .as_ref()
            .map_or_else(String::new, |(_, lines)| {
                lines.iter().map(Text::text).collect::<Vec<_>>().join(" ")
            });
        let told = self.outcome.as_ref().map_or(0.0, |(_, lines)| {
            #[expect(clippy::cast_precision_loss, reason = "a few lines")]
            let tall = GAP + TOLD + line * lines.len() as f32;
            tall
        });
        crate::shell::access::region(
            ui,
            id.with("said"),
            Rect::from_min_size(pos2(at.x, y), vec2(width, told.max(1.0))),
            crate::shell::access::Tone::Status,
            &said,
        );
        // The button points at the line that Windows will ask and at what
        // came of the press, described by both.
        let asks = self
            .asks
            .iter()
            .map(Text::text)
            .collect::<Vec<_>>()
            .join(" ");
        crate::shell::access::pointed(ui, id, false, &[asks, said.clone()]);
        if let Some((quiet, lines)) = &self.outcome {
            y += GAP + TOLD;
            for (index, text) in lines.iter().enumerate() {
                if index == 0 && !quiet {
                    // The glyph 0.14 of its size below the line's baseline.
                    let foot = y + baseline_in(Face::Body, size::TEXT, line) + 0.14 * GLYPH;
                    icons::paint(
                        ui,
                        Icon::Warning,
                        Rect::from_min_size(pos2(at.x, foot - GLYPH), vec2(GLYPH, GLYPH)),
                        palette.warn,
                    );
                    text.paint_in_line(painter, pos2(at.x + GLYPH, y), line);
                } else {
                    text.paint_in_line(painter, pos2(at.x, y), line);
                }
                y += line;
            }
        }
        let pressed = activated(ui, &response, false);
        pressed && state.installing.press(place, &mut state.requests)
    }
}

/// Lays out a row of a warning about the driver that carries the button -
/// the overview's card's and step 1 of the setup's: what is
/// said beside the button, and the button at the end of the row, or under
/// it at the end where the said cannot keep `least` beside it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Row {
    /// How wide what is said stands.
    pub(crate) said: f32,
    /// How wide the button's column stands.
    pub(crate) column: f32,
    /// Whether the column went under what is said.
    pub(crate) under: bool,
}

/// The row of `width` with a mark of `lead` and `gap` before what is said,
/// what is said no narrower than `least` beside the column, and the column
/// `natural` wide at most.
pub(crate) fn row(width: f32, lead: f32, gap: f32, least: f32, natural: f32) -> Row {
    let room = width - lead - gap;
    let least = least.min(room);
    if lead + gap + least + gap + natural <= width + 0.01 {
        Row {
            said: room - gap - natural,
            column: natural,
            under: false,
        }
    } else {
        Row {
            said: room,
            column: natural.min(width),
            under: true,
        }
    }
}

#[cfg(test)]
mod tests {
    //! The words for each warning and each outcome; the row's two shapes.

    use super::*;
    use crate::bridge::FailureCode;
    use crate::words::Speech;
    use crate::words::locale::Locale;

    fn german() -> Speech {
        Speech::new(Locale::restore(Some("de"), None, "de-DE"))
    }

    fn english() -> Speech {
        Speech::new(Locale::restore(Some("en"), None, "de-DE"))
    }

    /// Beside every warning that installing PawnIO again answers - missing,
    /// too old, a library not PawnIO's publisher's (ADR-0234) or older than
    /// this build loads (ADR-0269) - and beside no other; "Treiber
    /// installieren" for a file put back, "Treiber erneuern" for an older
    /// library.
    #[test]
    fn it_stands_beside_the_driver_s_warnings_and_no_other() {
        for code in [
            "driver_unavailable",
            "driver_outdated",
            "driver_untrusted",
            "driver_library_outdated",
        ] {
            assert!(offered_for(code), "{code}");
        }
        // A driver too new for this build, and a library signed with a
        // certificate this build does not know yet (ADR-0269): the PawnIO there
        // is newer than the one HardwareCockpit carries, and what helps is a
        // newer HardwareCockpit.
        for code in [
            "driver_too_new",
            "driver_certificate_new",
            "no_mainboard_chip",
            "emergency_unarmed",
            "unguarded",
        ] {
            assert!(!offered_for(code), "{code}");
        }
        for speech in [german(), english()] {
            let words: &dyn Words = &*speech;
            assert_eq!(
                word("driver_untrusted", false, words),
                words.driver_install()
            );
            assert_eq!(
                word("driver_library_outdated", false, words),
                words.driver_renew()
            );
        }
    }

    #[test]
    fn it_installs_a_missing_driver_and_renews_one_that_is_too_old() {
        for speech in [german(), english()] {
            let words: &dyn Words = &*speech;
            assert_eq!(
                word("driver_unavailable", false, words),
                words.driver_install()
            );
            assert_eq!(word("driver_outdated", false, words), words.driver_renew());
            // While the command line runs, the same word in either place.
            assert_eq!(
                word("driver_outdated", true, words),
                words.driver_installing()
            );
            assert_eq!(
                word("driver_unavailable", true, words),
                words.driver_installing()
            );
        }
    }

    #[test]
    fn each_outcome_is_said_in_words_of_its_own() {
        let speech = german();
        let words: &dyn Words = &*speech;
        assert_eq!(said(Outcome::Installed, words), words.driver_installed());
        assert_eq!(said(Outcome::Reboot, words), words.driver_reboot());
        let mut seen = std::collections::BTreeSet::new();
        for code in [
            FailureCode::Declined,
            FailureCode::Timeout,
            FailureCode::CliMissing,
            FailureCode::ElevatedFailed,
            FailureCode::InternalError,
        ] {
            assert!(seen.insert(said(Outcome::Refused(code), words)), "{code:?}");
        }
    }

    #[test]
    fn the_button_goes_under_what_is_said_where_the_row_has_no_room() {
        // The overview's loop at 1240 px: 500.95 wide, the column 233.91,
        // what is said 244.05 beside it (measured).
        let beside = row(500.95, 7.0, 8.0, 240.0, 233.91);
        assert!(!beside.under);
        assert!((beside.said - 244.04).abs() < 0.01, "{beside:?}");
        // Narrower than 20em beside it: under, and what is said takes the
        // line after the dot.
        let under = row(480.0, 7.0, 8.0, 240.0, 233.91);
        assert!(under.under);
        assert!((under.said - 465.0).abs() < 0.01);
        assert!((under.column - 233.91).abs() < 0.01);
        // A sentence wider than the row after a press: the column on a line
        // of its own, as wide as the row.
        let told = row(500.95, 7.0, 8.0, 240.0, 1200.0);
        assert!(told.under);
        assert!((told.column - 500.95).abs() < 0.01);
    }

    #[test]
    fn the_button_s_baseline_is_its_shield_s_foot() {
        // Measured: the shield's foot 19.69 under the button's top.
        assert!((baseline() - 19.69).abs() < 0.05, "{}", baseline());
    }

    /// "says each refusal in words of its own": `unreachable` said as a
    /// start that failed, which the window cannot tell from it, and a code
    /// this build does not know named in its sentence.
    #[test]
    fn each_refusal_is_said_in_words_of_its_own_and_an_unknown_code_is_named() {
        let speech = german();
        let words: &dyn Words = &*speech;
        assert_eq!(
            words.driver_install_refusal("unreachable"),
            words.driver_install_refusal("elevated_failed")
        );
        assert!(
            words
                .driver_install_refusal("something_new")
                .contains("something_new")
        );
        // Good news carries no warning mark: an installed driver and a
        // restart needed are answers, a declined prompt is quiet.
        assert!(Outcome::Installed.quiet());
        assert!(Outcome::Reboot.quiet());
        assert!(!Outcome::Refused(FailureCode::ElevatedFailed).quiet());
    }

    /// Decided on 2026-11-14: a setup that is not the one HardwareCockpit
    /// came with is said as that, with the way out - not as a failure to be
    /// looked into at a command prompt - and with the mark.
    #[test]
    fn a_setup_not_the_one_carried_is_said_with_the_way_out() {
        let speech = german();
        let refused = Outcome::Refused(FailureCode::SetupAltered);
        let sentence = said(refused, &*speech);
        assert_ne!(sentence, speech.driver_install_refusal("elevated_failed"));
        assert!(
            sentence.starts_with(
                "Das Installationsprogramm des Treibers ist nicht das, das mit HardwareCockpit kam"
            ),
            "{sentence}"
        );
        assert!(
            sentence.ends_with(
                "Die Installation von HardwareCockpit zu wiederholen legt das richtige wieder hin."
            ),
            "{sentence}"
        );
        assert!(!refused.quiet());
    }
}

#[cfg(test)]
#[cfg(feature = "mock")]
mod pressed {
    //! The button on the overview of the made-up machine whose driver is
    //! missing (`--mock-driver=missing`).

    use egui::accesskit::Role;

    use crate::mock::address::{Address, DriverWord};
    use crate::requests::{Errand, Reply};
    use crate::testing::{Opening, Widget, Window};

    fn missing() -> Window {
        Opening::default()
            .address(Address {
                driver: DriverWord::Missing,
                ..Address::PLAIN
            })
            .open()
    }

    /// The live region standing under the button: the first status read
    /// after it.
    fn outcome_of(window: &Window, button: &str) -> Widget {
        let read = window.widgets();
        let at = read
            .iter()
            .position(|widget| widget.role == Role::Button && widget.name == button)
            .unwrap_or_else(|| panic!("the button {button}"));
        read[at..]
            .iter()
            .find(|widget| widget.role == Role::Status)
            .cloned()
            .unwrap_or_else(|| panic!("a region after the button"))
    }

    /// "Installs a driver that is missing, and says that Windows will ask": the
    /// button's word, the line that Windows will ask printed and the button
    /// described by it, the button free, and the region for what comes of a
    /// press there, empty, before there is anything to say.
    #[test]
    fn a_missing_driver_is_installed_and_windows_is_said_to_ask() {
        let window = missing();
        let speech = window.state.speech;
        let button = window.find(Role::Button, speech.driver_install());
        assert!(!button.disabled);
        let asks = speech.driver_install_asks();
        assert!(
            window
                .texts()
                .iter()
                .any(|text| asks.starts_with(text.as_str()) && !text.is_empty())
        );
        assert!(
            button
                .description
                .as_deref()
                .is_some_and(|said| said.contains(asks)),
            "{button:?}"
        );
        assert_eq!(outcome_of(&window, speech.driver_install()).name, "");
    }

    /// "says that the driver is installed once the command line has
    /// answered": said in the region, no warning mark, the button free
    /// again and described by what came of it.
    #[test]
    fn an_installed_driver_is_said_once_the_command_line_has_answered() {
        let mut window = missing();
        let speech = window.state.speech;
        let _ = window.errands();
        window.press(Role::Button, speech.driver_install());
        let errands = window.errands();
        let (_, reply) = errands
            .into_iter()
            .find(|(errand, _)| *errand == Errand::InstallDriver)
            .unwrap_or_else(|| panic!("the command line asked for"));
        assert!(matches!(reply, Reply::DriverInstalled(_)));
        window.answer(reply, &Ok(serde_json::Value::Null));
        window.run(2);
        let button = window.find(Role::Button, speech.driver_install());
        assert!(!button.disabled);
        let installed = speech.driver_installed();
        assert_eq!(outcome_of(&window, speech.driver_install()).name, installed);
        assert!(
            button
                .description
                .as_deref()
                .is_some_and(|said| said.contains(installed)),
            "{button:?}"
        );
    }
}

/// The button on the tests' window: the button in the
/// overview's row of the driver's warning pressed, the made-up Windows
/// answering as `--mock-install=` says (`errand_at`), and a driver it
/// installed the made-up service switched to one in use
/// (`Window::readdress`), as the mock's restart of its service leaves it.
/// Nothing is installed.
#[cfg(test)]
#[cfg(feature = "mock")]
mod pressed_on_the_overview {
    use egui::accesskit::Role;

    use crate::mock::address::{Address, DriverWord, InstallWord};
    use crate::testing::{Opening, Window};

    /// The warning's first words: the sentence may wrap in the row.
    const OUTDATED: &str = "Der Kerneltreiber ist zu alt";
    const RENEW: &str = "Treiber erneuern";
    const INSTALL: &str = "Treiber installieren";
    const REBOOT: &str = "Der Treiber ist installiert und braucht einen Neustart des Rechners. Bis dahin liest HardwareCockpit nur und steuert keine Lüfter.";
    const DECLINED: &str = "Die Nachfrage von Windows wurde abgelehnt. Installiert wurde nichts.";

    fn overview(driver: DriverWord, install: InstallWord) -> Window {
        Opening::default()
            .address(Address {
                driver,
                install,
                ..Address::PLAIN
            })
            .open()
    }

    /// What the live region under the button says.
    fn outcome(window: &Window, button: &str) -> String {
        let read = window.widgets();
        let at = read
            .iter()
            .position(|widget| widget.role == Role::Button && widget.name == button)
            .unwrap_or_else(|| panic!("the button {button}"));
        read[at..]
            .iter()
            .find(|widget| widget.role == Role::Status)
            .map(|widget| widget.name.clone())
            .unwrap_or_default()
    }

    fn says(window: &Window, warning: &str) -> bool {
        window.texts().join(" ").contains(warning)
    }

    /// "a press installs the driver, and the warning goes once the service
    /// is back": the setup asked for once, and with the driver in use the
    /// warning and its button are gone and the readings are there.
    #[test]
    fn a_press_installs_the_driver_and_the_warning_goes_once_the_service_is_back() {
        let mut window = overview(DriverWord::Outdated, InstallWord::Ok);
        assert!(says(&window, OUTDATED));
        window.press(Role::Button, RENEW);
        let answered = window.answer_from_mock();
        assert_eq!(
            answered
                .iter()
                .filter(|errand| *errand == "InstallDriver")
                .count(),
            1,
            "{answered:?}"
        );
        window.readdress(Address::PLAIN);
        window.run(2);
        assert!(!says(&window, OUTDATED));
        assert_eq!(window.try_find(Role::Button, RENEW), None);
        assert!(
            window
                .under(Role::Navigation, "Hauptnavigation")
                .iter()
                .any(|link| link.role == Role::Link
                    && link.name == "Prozessor"
                    && link.description.is_some())
        );
    }

    /// "a driver that waits for a restart of the computer says so, and its
    /// warning stays".
    #[test]
    fn a_driver_that_waits_for_a_restart_of_the_computer_says_so_and_its_warning_stays() {
        let mut window = overview(DriverWord::Missing, InstallWord::Reboot);
        window.press(Role::Button, INSTALL);
        window.answer_from_mock();
        window.run(2);
        assert_eq!(outcome(&window, INSTALL), REBOOT);
        assert!(says(&window, "Der Kerneltreiber ist nicht verfügbar"));
        assert!(window.try_find(Role::Button, INSTALL).is_some());
    }

    /// "a declined prompt is said under the button that was pressed".
    #[test]
    fn a_declined_prompt_is_said_under_the_button_that_was_pressed() {
        let mut window = overview(DriverWord::Outdated, InstallWord::Declined);
        window.press(Role::Button, RENEW);
        window.answer_from_mock();
        window.run(2);
        assert_eq!(outcome(&window, RENEW), DECLINED);
        assert!(window.try_find(Role::Button, RENEW).is_some());
    }

    /// ADR-0234: a library refused for its signature is said in words of
    /// its own, and the button that installs PawnIO again stands beside
    /// them; a press puts the driver in use.
    #[test]
    fn a_refused_library_is_said_and_installed_again() {
        let mut window = overview(DriverWord::Untrusted, InstallWord::Ok);
        assert!(says(
            &window,
            "Die Bibliothek des Kerneltreibers trägt keine gültige Signatur"
        ));
        assert!(!says(&window, "Der Kerneltreiber ist nicht verfügbar"));
        window.press(Role::Button, INSTALL);
        let answered = window.answer_from_mock();
        assert!(
            answered.iter().any(|errand| errand == "InstallDriver"),
            "{answered:?}"
        );
        window.readdress(Address::PLAIN);
        window.run(2);
        assert!(!says(&window, "trägt keine gültige Signatur"));
        assert_eq!(window.try_find(Role::Button, INSTALL), None);
    }

    /// ADR-0269: a library signed with a certificate this build does not know yet
    /// is said in words of its own - an update of HardwareCockpit helps - and no
    /// button stands beside them: installing PawnIO again would not.
    #[test]
    fn a_certificate_this_build_does_not_know_is_said_without_the_button() {
        let window = overview(DriverWord::CertificateNew, InstallWord::Ok);
        assert!(says(
            &window,
            "PawnIO ist mit einem Zertifikat signiert, das diese Version von HardwareCockpit noch nicht kennt"
        ));
        assert!(!says(&window, "trägt keine gültige Signatur"));
        assert!(!says(&window, "Der Kerneltreiber ist nicht verfügbar"));
        assert_eq!(window.try_find(Role::Button, INSTALL), None);
        assert_eq!(window.try_find(Role::Button, RENEW), None);
    }

    /// ADR-0269: an older library than this build loads is said as older, in
    /// words of its own, with the button that renews the driver; a press puts
    /// the driver in use.
    #[test]
    fn an_older_library_is_said_and_renewed() {
        let mut window = overview(DriverWord::LibraryOutdated, InstallWord::Ok);
        assert!(says(
            &window,
            "Die Bibliothek des Kerneltreibers ist zu alt"
        ));
        assert!(!says(&window, "trägt keine gültige Signatur"));
        assert_eq!(window.try_find(Role::Button, INSTALL), None);
        window.press(Role::Button, RENEW);
        let answered = window.answer_from_mock();
        assert!(
            answered.iter().any(|errand| errand == "InstallDriver"),
            "{answered:?}"
        );
        window.readdress(Address::PLAIN);
        window.run(2);
        assert!(!says(
            &window,
            "Die Bibliothek des Kerneltreibers ist zu alt"
        ));
        assert_eq!(window.try_find(Role::Button, RENEW), None);
    }
}
