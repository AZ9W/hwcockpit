// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The window's pictures (ADR-0218, "The kept pictures").
//!
//! Each [`Shot`] is drawn from the made-up service (`mock::model_at`) at a
//! fixed second, without a window. The boxes and regions below were
//! measured, each on the day it names.
//!
//! The shots serve three ways. Some are kept in the repository as the
//! window's own reference, drawn and held against it in every run; the user
//! guide's pictures are drawn in the same way; and
//! `scripts\compare-pictures.ps1` draws every one into
//! `target/pictures/egui/` and compares each with an earlier picture of the
//! same name in `target/pictures/reference/`, where there is one: the share
//! of pixels that differ by more than [`TOLERANCE`] in a channel, and a
//! picture of where, in `target/pictures/difference/`. That test is ignored
//! in an ordinary run. They draw with wgpu on the adapter egui_kittest
//! prefers, the processor's own (WARP on Windows).

use std::path::{Path, PathBuf};

use egui::{Pos2, RawInput, Rect, Vec2, ViewportId, vec2};
use egui_kittest::TestRenderer;
use egui_kittest::wgpu::WgpuTestRenderer;
use image::{Rgba, RgbaImage};

use crate::bridge::FailureCode;
use crate::look;
use crate::mock::address::{
    Address, BatteryWord, BoardWord, Boot, ConfigWord, CpuWord, CurveWord, DriveWord, DriverWord,
    GraphicsWord, MachineWord, PowerWord, RightsWord, Scenario, ServiceWord, StartWord,
    TelemetryWord, Tiers, WifiWord,
};
use crate::model::Model;
use crate::pages::setup_wizard::{MEASURED_FIRST, Pictured};
use crate::preferences::{LogStrip, Preferences};
use crate::shell::start::Start;
use crate::shell::starting::{Outcome, Starting};
use crate::shell::{self, Shape, State, Window};
use crate::words::Speech;
use crate::words::locale::Locale;

// The user guide's pictures, drawn from the same shots.
mod guide;
// The window's own pictures, kept as its reference.
mod kept;

/// The size the window opens in, as the pictures are taken at, at one pixel
/// per point.
const SIZE: Vec2 = vec2(1240.0, 760.0);

/// The display language the pictures are drawn in.
const DISPLAY: &str = "de-DE";

/// How far a channel may part, out of 255, before the pixel counts as
/// different: what anti-aliasing alone moves an edge by is not what the
/// comparison is for.
const TOLERANCE: u8 = 16;

/// One picture of both windows.
#[expect(
    clippy::struct_excessive_bools,
    reason = "each switch is one setting of the window the picture is taken in, set apart"
)]
struct Shot {
    /// Its name, the file's stem on both sides.
    name: &'static str,
    /// The page, as its address names it after `#/`.
    at: &'static str,
    /// The instant the made-up machine is opened at.
    instant: &'static str,
    /// How many seconds after it the picture is taken.
    seconds: u64,
    /// Windows in its dark mode, which "System" follows.
    dark: bool,
    /// The theme chosen in the header's switch, where one is: the word
    /// `ui.json` stores.
    theme: Option<&'static str>,
    /// The side bar folded by its button.
    folded: bool,
    /// The processor page's groups drawn as bands, chosen by the switch.
    bands: bool,
    /// The window's size, in pixels.
    size: Vec2,
    /// The made-up service's switches: `--mock-scenario=`, `--mock-start=`
    /// and `--mock-boot=` and the others.
    address: Address,
    /// How many milliseconds past `seconds` the picture is taken: the clock
    /// runs on so far, after a press where one is made.
    after_ms: u64,
    /// The picture is of the start screen, while it stands.
    start: bool,
    /// What came of "Dienst starten", pressed at `seconds`, `after_ms`
    /// before the picture.
    outcome: Option<Outcome>,
    /// What came of "Treiber installieren" on the overview, pressed at
    /// `seconds`, `after_ms` before the picture.
    installed: Option<crate::installing::Outcome>,
    /// The language stored, where one is: German on a German Windows
    /// otherwise, as Windows reports it.
    language: Option<&'static str>,
    /// The strip with the log stored open, at its own height and not
    /// following, as the window opens: stored before the window opens.
    strip: bool,
    /// The command palette opened with Ctrl+K at `seconds` and this typed
    /// into its field.
    palette: Option<&'static str>,
    /// "Befehl kopieren" pressed in the connection panel at `seconds`, and
    /// its receipt standing `after_ms` later.
    copied: bool,
    /// The page *Wifi* in front of a search that is already done: what
    /// `--mock-wifi=` answers (`mock/wireless.rs`), held without a thread
    /// having run, so that the picture is of the page with its list and
    /// its occupancy and not of the empty state (ADR-0278).
    searched: bool,
    /// And with a row of its table picked: the shape in the picture
    /// ringed, the row marked, and everything known about that network
    /// in the box under the table (ADR-0281, ADR-0282). The number is
    /// the network's place in the made-up search's own list.
    wifi_pick: Option<usize>,
    /// "Exportieren …" pressed on the settings page at `seconds`, and the
    /// export's receipt with "Ordner öffnen" standing `after_ms` later,
    /// the made-up Windows having answered 300 ms after the press
    /// (`EXPORTED_MS` in `mock/standing.rs`).
    exported: bool,
    /// "Alles ans BIOS" pressed at `seconds` and answered 300 ms later: the
    /// receipt with "Regelung wieder aufnehmen" standing `after_ms` after
    /// the press (ADR-0244). With [`RELEASED`] among the steps the made-up
    /// service has every output with the BIOS, as the answer says.
    released: bool,
    /// The zoom the window opens at, as `--mock-zoom=` makes it:
    /// the status bar says it.
    zoom: Option<f64>,
    /// Boxes inside the picture whose share apart is said by itself, besides
    /// the regions: what the shot is about - the palette, the toast.
    boxes: &'static [(&'static str, [u32; 4])],
    /// The picture is of the overview's hour alone: the page scrolled until
    /// the hour stands at the top of the column, and the hour cut out where
    /// it is drawn.
    charts: bool,
    /// The window both charts draw, in minutes, chosen by its button where
    /// it is not the five the page opens with.
    range: Option<u32>,
    /// The page scrolled to its foot, for the cards under the hour.
    bottom: bool,
    /// A sensor picked on the sensors page by a press on its row, by its
    /// identifier: the detail's card with its hour.
    picked: Option<&'static str>,
    /// The first point of the curve on the curve editor's workbench moved up
    /// a step with its arrow key and let go: the draft holds a change.
    nudged: bool,
    /// Another curve put on the curve editor's workbench, by its identifier,
    /// as a press on its row in the list puts it, its profile's tab
    /// first.
    curve: Option<&'static str>,
    /// The curve on the workbench read as another kind, as a press on that
    /// kind in its bar reads it.
    kind: Option<&'static str>,
    /// A custom sensor put on the workbench, by its identifier, as a press
    /// on its row under the list puts it.
    sensor: Option<&'static str>,
    /// Outputs put on the curve on the workbench, as "+", their boxes and
    /// "Hinzufügen" of "Lüfter dieser Kurve" put them.
    fans: &'static [&'static str],
    /// Every section of the curve's settings under its graph open, as
    /// their bands open them (ADR-0275).
    unfolded: bool,
    /// Typed into the log page's search field, which is left again: the
    /// list narrowed to what matches.
    search: Option<&'static str>,
    /// The strip with the log stored open on the page named, and its newest
    /// line pressed once its lines are there: the log page opened on that
    /// line, picked (ADR-0126).
    handover: bool,
    /// "Eigene Werte" pressed on the settings page's emergency rule card:
    /// its three fields.
    own: bool,
    /// What was done on the page before the picture, as the made-up service
    /// keeps it: the program's request allowed, a switch stored on
    /// (`mock::Step`).
    steps: &'static [crate::mock::Step],
    /// The detailed report pressed on the settings page's report card: still
    /// running so many seconds in, or its text on screen in the dialog.
    detailed: Option<DetailedShot>,
    /// The setup opened from the palette and walked to a step.
    setup: Option<Pictured>,
    /// A question of the frame raised by its button at `seconds`; with a
    /// refusal, its "yes" pressed as well and refused by the made-up Windows.
    dialog: Option<DialogShot>,
    /// The sheet of the mark that says this opened by a press at
    /// `seconds`.
    sheet: Option<fn(&dyn crate::words::Words) -> &'static str>,
    /// The curve editor's menus and dialogues, pressed open once the page
    /// stands.
    curves: Option<crate::pages::curve_editor::Pictured>,
    /// The header's light pressed at `seconds`: the list of alarms and
    /// warnings under it (`shell/messages.rs`).
    messages: bool,
    /// The window's close button pressed after `nudged`: the question on
    /// closing with a draft unsaved (`shell/closing.rs`).
    closed: bool,
    /// "Beenden" chosen in the tray's menu after `nudged`: the same
    /// question in the words of ending (`State::quit_requested`).
    quitting: bool,
    /// The count in the head of the overview's chart of this kind pressed:
    /// the sheet that picks its lines (ADR-0093).
    lines: Option<&'static str>,
    /// The pointer brought to this point once the page stands, 400 ms
    /// before the picture: the tip of what is under it.
    hover: Option<Pos2>,
    /// A contrast theme in fixed colours, on the ground of `dark`
    /// (`look::CONTRAST_BLACK`, `look::CONTRAST_WHITE`).
    forced: bool,
    /// The display language Windows reports, which the window speaks where
    /// no language is stored.
    display: &'static str,
    /// Pixels per point: 1 as the window opens on a screen at 100 %, 2 as a
    /// panel at 200 % draws it, the picture twice as wide and as high.
    scale: f32,
}

/// Which question of the frame a picture shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum DialogShot {
    /// One of the three questions about the service.
    Service(crate::stopping::Question),
    /// The same, its "yes" pressed and refused with this code.
    Refused(crate::stopping::Question, FailureCode),
    /// The calibration's dialog of an output opened by "Kalibrieren", as
    /// far as the bench shot says.
    Calibration(&'static str, BenchShot),
    /// The proof's dialog of an output opened by "Schreiben nachweisen".
    Proof(&'static str, BenchShot),
    /// The list of saved copies opened by "Stand wählen …" on the settings
    /// page, read as it opens.
    Backups,
    /// The first copy put back from it: the question after the restore.
    BackupsKept,
    /// The import's summary of the made-up file, opened by "Importieren …"
    /// at this second; with the refusal of the service where one is given.
    Import(u64, Option<FailureCode>),
    /// The made-up file imported: the question after it.
    ImportKept,
}

/// How far a dialog of the bench has come in a picture.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum BenchShot {
    /// As it opens: the form.
    Form,
    /// Its start pressed 50 ms after it opened, the made-up service told
    /// the same (`mock::Step`): the run as far as the shot's moment.
    Run,
    /// The same, the table of measured points opened at the end.
    Table,
}

/// The output the bench's pictures are of: the rear case fan, measured by
/// the setup's pictures as well, its row opened on the outputs' page.
const BENCH_OUTPUT: &str = MEASURED_FIRST;
const BENCH_PAGE: &str = "rules/outputs?open=lpc%2Fnct6779d%2Fcontrol%2F2";

/// How far the detailed report of a picture has come.
#[derive(Debug, Clone, Copy, PartialEq)]
enum DetailedShot {
    /// Running, pressed so many seconds before the picture with every tick
    /// off.
    Running(f64),
    /// Its text arrived and shown.
    Shown,
}

impl Shot {
    /// A shot of the window as it opens on a page, Windows dark or light.
    const fn of(name: &'static str, at: &'static str, dark: bool) -> Self {
        Self {
            name,
            at,
            instant: "2026-10-12T07:06:00Z",
            seconds: 5,
            dark,
            theme: None,
            folded: false,
            bands: false,
            size: SIZE,
            address: Address {
                scenario: Scenario::Normal,
                start: StartWord::Ok,
                boot: Boot::Quick,
                history: Tiers::Hour,
                ..Address::PLAIN
            },
            after_ms: 100,
            start: false,
            outcome: None,
            installed: None,
            language: None,
            strip: false,
            palette: None,
            copied: false,
            searched: false,
            wifi_pick: None,
            exported: false,
            released: false,
            zoom: None,
            boxes: &[],
            charts: false,
            range: None,
            bottom: false,
            picked: None,
            nudged: false,
            curve: None,
            kind: None,
            sensor: None,
            fans: &[],
            unfolded: false,
            search: None,
            handover: false,
            own: false,
            steps: &[],
            detailed: None,
            setup: None,
            dialog: None,
            sheet: None,
            curves: None,
            messages: false,
            closed: false,
            quitting: false,
            lines: None,
            hover: None,
            forced: false,
            display: DISPLAY,
            scale: 1.0,
        }
    }

    /// The catalogue the shot is drawn in: in the shot's display language,
    /// not this machine's, so that the picture is the same on every
    /// Windows.
    fn speech(&self) -> Speech {
        Speech::new(Locale::restore(self.language, None, self.display))
    }

    /// What the window is handed for a pass `later` seconds after the
    /// shot's moment: its size, the clock, and the pointer where the shot
    /// brings it.
    fn input(&self, later: f64) -> RawInput {
        let mut input = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, self.size)),
            time: Some(self.time() + later),
            events: self
                .hover
                .map(|at| vec![egui::Event::PointerMoved(at)])
                .unwrap_or_default(),
            ..RawInput::default()
        };
        if let Some(viewport) = input.viewports.get_mut(&ViewportId::ROOT) {
            viewport.native_pixels_per_point = Some(self.scale);
        }
        input
    }

    /// The frame's state the shot is taken in, for this model.
    #[expect(
        clippy::too_many_lines,
        reason = "what each kind of shot sets, one after the other"
    )]
    fn state(&self, model: &Model) -> State {
        let mut state = State::from_preferences(&Preferences {
            theme: self.theme.map(str::to_owned),
            sidebar_folded: Some(self.folded),
            last_page: Some(format!("#/{}", self.at)),
            log_strip: (self.strip || self.handover).then_some(LogStrip {
                open: true,
                height: None,
                follow: false,
            }),
            ..Preferences::default()
        });
        state.system_dark = self.dark;
        if self.forced {
            state.asked.contrast = Some(if self.dark {
                look::CONTRAST_BLACK
            } else {
                look::CONTRAST_WHITE
            });
        }
        state.speech = self.speech();
        if let Some(factor) = self.zoom {
            state.zoom = shell::zoom::Zoom::from_stored(Some(factor));
        }
        if self.bands {
            state.processor.shape = crate::words::GroupShape::Bands;
        }
        match self.detailed {
            Some(DetailedShot::Running(elapsed)) => {
                state.detailed.running = Some(crate::pages::settings::detailed::Running {
                    ticks: crate::pages::settings::detailed::Ticks::default(),
                    since: self.time() - elapsed,
                    seconds: 60,
                });
            }
            Some(DetailedShot::Shown) => {
                let errand = crate::requests::Errand::Detailed {
                    load: false,
                    firmware: false,
                    registers: false,
                };
                if let Ok(report) = crate::mock::errand_at(
                    self.instant,
                    self.seconds,
                    self.after_ms,
                    self.address,
                    errand,
                ) {
                    state.detailed.result = Some(crate::pages::settings::detailed::Text {
                        text: report["text"].as_str().unwrap_or_default().to_owned(),
                        name: report["report"].as_str().unwrap_or_default().to_owned(),
                    });
                }
            }
            None => {}
        }
        match self.dialog {
            Some(DialogShot::Service(question)) => {
                state.stopping = crate::stopping::Stopping::pictured(question, None);
            }
            Some(DialogShot::Refused(question, code)) => {
                state.stopping = crate::stopping::Stopping::pictured(
                    question,
                    Some(crate::stopping::Outcome::Refused(code)),
                );
            }
            Some(DialogShot::Calibration(control, bench)) => {
                state.calibrations.show(control);
                if bench != BenchShot::Form {
                    state.calibrations.begin(control, "", &mut state.requests);
                    let _ = state.requests.take();
                    state.calibrations.answered(
                        crate::requests::Reply::CalibrationStarted,
                        &Ok(serde_json::json!({})),
                        &mut state.requests,
                    );
                    for (method, word) in self.workbench() {
                        if method == "calibration.progress"
                            && let Ok(progress) = serde_json::from_value(word)
                        {
                            state
                                .calibrations
                                .follow(Some(&progress), true, model.config_changes);
                        }
                    }
                    let _ = state.calibrations.take_ended();
                }
            }
            Some(DialogShot::Proof(control, bench)) => {
                state.proofs.show(control);
                if bench != BenchShot::Form {
                    state.proofs.begin(control, None, &mut state.requests);
                    let _ = state.requests.take();
                    state.proofs.answered(
                        crate::requests::Reply::ProofStarted,
                        &Ok(serde_json::json!({})),
                        &mut state.requests,
                    );
                    for (method, word) in self.workbench() {
                        if method == "proof.progress"
                            && let Ok(progress) = serde_json::from_value(word)
                        {
                            state.proofs.follow(Some(&progress), true);
                        }
                    }
                }
            }
            // Read as it opens, as the made-up service answers it.
            Some(DialogShot::Backups) => state.backups.show(&mut state.requests),
            Some(DialogShot::BackupsKept) => {
                if let Some(kept) = self.backups_kept() {
                    state.backups = kept;
                }
            }
            Some(DialogShot::Import(at, refused)) => {
                if let Some(opened) = self.opened(at) {
                    state.transfer = crate::transfer::Transfer::pictured(
                        opened,
                        refused.map(crate::bridge::Failure::of),
                    );
                }
            }
            Some(DialogShot::ImportKept) => {
                if let Some(opened) = self.opened(self.seconds) {
                    state.transfer = crate::transfer::Transfer::pictured_kept(
                        crate::contents::contents_of(&opened.config, None),
                    );
                }
            }
            None => {}
        }
        if let Some(says) = self.sheet {
            state.focus.sheet_wanted = Some(says(&*state.speech).to_owned());
        }
        state.messages.open = self.messages;
        // A question that comes by itself, nothing pressed before it: the
        // control its focus lands on is ringed.
        if self.address.external == crate::mock::address::ExternalWord::Asks
            && self.steps.is_empty()
        {
            state.focus.unpressed();
        }
        if let Some(query) = self.palette {
            state.command_palette.show(None);
            query.clone_into(&mut state.command_palette.query);
        }
        if self.copied {
            #[expect(clippy::cast_precision_loss, reason = "a few seconds")]
            let pressed = self.seconds as f64;
            let said = state.speech.log_copied();
            state
                .toasts
                .show(shell::toasts::ToastKind::Ok, said, None, pressed);
        }
        if self.searched {
            state
                .wireless
                .hold(crate::mock::wireless::searched(self.address.wifi));
        }
        if let Some(picked) = self.wifi_pick {
            // The card has no name until the service has answered, and
            // the held search goes to whichever card is shown - so the
            // pick goes to the same nameless one, and travels with it.
            state.wireless.pick(picked);
        }
        if self.exported {
            #[expect(clippy::cast_precision_loss, reason = "a few seconds")]
            let answered = self.seconds as f64 + 0.3;
            let speech = state.speech;
            let words: &dyn crate::words::Words = &*speech;
            let path = crate::mock::standing::EXPORTED_TO;
            state.toasts.offer(
                shell::toasts::ToastKind::Ok,
                words.exported(),
                Some(&words.exported_to(path)),
                Some(shell::toasts::ToastAction::new(
                    words.export_reveal(),
                    shell::toasts::Does::Reveal(path.to_owned()),
                )),
                answered,
            );
        }
        if self.released {
            // Through the window's one handover, as the answer arrives.
            #[expect(clippy::cast_precision_loss, reason = "a few seconds")]
            let answered = self.seconds as f64 + 0.3;
            let speech = state.speech;
            state.handover.answered(
                true,
                &Ok(serde_json::json!({ "released": true })),
                &mut state.toasts,
                answered,
                &*speech,
            );
        }
        if let Some(range) = self.range {
            // Both of the overview's charts over the span, as a choice kept
            // in `ui.json` would draw them (ADR-0293).
            for key in [
                crate::charts::spans::key::OVERVIEW_TEMPERATURE,
                crate::charts::spans::key::OVERVIEW_SPEED,
            ] {
                let _ = state.spans.choose(key, range);
            }
        }
        if self.bottom {
            // As far as it goes: the frame holds it to the page's foot.
            state.scroll = (
                Some(shell::route::Page::of(&format!("#/{}", self.at))),
                f32::MAX,
            );
        }
        if let Some(id) = self.picked
            && let Some(at) = model.sensors.iter().position(|sensor| sensor.id == id)
        {
            state.sensors.picked = Some(crate::pages::sensors::list::Pick {
                at,
                id: id.to_owned(),
            });
        }
        if let Some(search) = self.search {
            state.logs.searched(search);
        }
        if self.start {
            // Begun with the window, at the made-up machine's opening.
            state.start = Some(Start::still_since(0.0));
        }
        if let Some(outcome) = self.outcome {
            state.starting = Starting::ended(outcome, model.lost_at, shell::starting::Place::Panel);
        }
        if let Some(outcome) = self.installed {
            state.installing =
                crate::installing::Installing::ended(crate::installing::Place::Overview, outcome);
        }
        state
    }

    /// What the made-up service told of its workbench by the shot's moment,
    /// with the shot's steps done to it.
    fn workbench(&self) -> Vec<(&'static str, serde_json::Value)> {
        crate::mock::workbench_after(
            self.instant,
            self.seconds,
            self.after_ms,
            self.address,
            &*self.speech(),
            self.steps,
        )
    }

    /// The file the made-up Windows hands over for an import at `at` seconds.
    fn opened(&self, at: u64) -> Option<crate::transfer::Opened> {
        let file = crate::mock::opened_at(self.instant, at, self.address, &*self.speech())?;
        serde_json::from_value(file).ok()
    }

    /// The question after the newest copy was put back, chosen and "Diesen
    /// Stand wiederherstellen" pressed: the made-up service puts the content back
    /// as it was, so what is in force after it is counted as what was before.
    fn backups_kept(&self) -> Option<crate::backups::Backups> {
        let ask = |method: &str| {
            crate::mock::answer_at(
                self.instant,
                self.seconds,
                self.after_ms,
                self.address,
                &*self.speech(),
                method,
                serde_json::json!({}),
            )
            .ok()
        };
        let list: hwcockpit_ipc::BackupList =
            serde_json::from_value(ask("config.backups")?).ok()?;
        let taken = list
            .backups
            .iter()
            .find(|copy| copy.revision.is_some())?
            .taken;
        let stored: hwcockpit_ipc::ConfigResult =
            serde_json::from_value(ask("config.get")?).ok()?;
        let contents = crate::contents::contents_of(&stored.config, None);
        Some(crate::backups::Backups::pictured_kept(
            crate::backups::Compared {
                taken,
                now: Some(contents.clone()),
                before: contents,
            },
        ))
    }

    /// The moment of the picture, in seconds after the window began.
    fn time(&self) -> f64 {
        #[expect(clippy::cast_precision_loss, reason = "a few seconds in milliseconds")]
        let ms = (self.seconds * 1000 + self.after_ms) as f64;
        ms / 1000.0
    }

    /// The frame's regions in the picture, in pixels, each `(left, top,
    /// right, bottom)` with the right and bottom edge left out: the header
    /// down to the row its border ends in, the side bar beside it, the
    /// status bar, the page area, and the strip with the log under it where
    /// the shot has it open. Measured on 2026-10-30: the header 52.39 px high
    /// in one row and 91.14 in two, so its last rows of pixels are the 53rd
    /// and the 92nd; the side bar 216 px wide and 56 folded; the status bar
    /// the last 30; the strip 161 over it (`shell::regions_with`). The
    /// header's height is the least at the shot's width
    /// (`shell::least_header`): every shot stands where the header's group
    /// keeps a line of its own, and a header of more lines would show in the
    /// picture as well.
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        clippy::cast_precision_loss,
        reason = "the frame's lengths are a few hundred pixels"
    )]
    fn regions(&self) -> Vec<(&'static str, [u32; 4])> {
        let shape = Shape::at(self.size.x, self.folded);
        let screen = Rect::from_min_size(Pos2::ZERO, self.size);
        let strip = self.strip.then_some(shell::strip::DEFAULT_HEIGHT as f32);
        let regions = shell::regions_with(screen, shape, shell::least_header(self.size.x), strip);
        let (width, height) = (self.size.x as u32, self.size.y as u32);
        let header = regions.header.max.y.ceil() as u32;
        let side = regions.side.max.x.round() as u32;
        let status = regions.status.min.y.round() as u32;
        let page = regions
            .strip
            .map_or(status, |strip| strip.min.y.round() as u32);
        let mut all = vec![
            ("header", [0, 0, width, header]),
            ("side bar", [0, header, side, status]),
            ("status bar", [0, status, width, height]),
            ("page area", [side, header, width, page]),
        ];
        if page < status {
            all.push(("log strip", [side, page, width, status]));
        }
        all
    }
}

/// The pictures taken.
const SHOTS: &[Shot] = &[
    Shot::of("overview-dark", "overview", true),
    Shot::of("overview-light", "overview", false),
    // The header in two rows and the side bar folded by the width.
    Shot {
        size: vec2(1000.0, 760.0),
        ..Shot::of("narrow-dark", "overview", true)
    },
    // The least size Windows lets the window be made: a half of a screen
    // of 1920 by 1080 at 150 % (`LEAST_SIZE` in `app.rs`).
    Shot {
        size: vec2(crate::app::LEAST_SIZE.0, crate::app::LEAST_SIZE.1),
        ..Shot::of("least-dark", "overview", true)
    },
    // The side bar folded by its button.
    Shot {
        folded: true,
        ..Shot::of("folded-dark", "overview", true)
    },
    // "Hell" chosen while Windows is dark.
    Shot {
        theme: Some("light"),
        ..Shot::of("chosen-light", "overview", true)
    },
    // The processor's page as it opens: the head, the row of readings and
    // the groups of the cores as rows. The boxes are the card's parts,
    // measured in the mock on 2026-10-31: the head from 101.64 to 142.11,
    // the row of readings to 272.52, the groups' stage to 751.25.
    Shot {
        boxes: PROCESSOR_BOXES,
        ..Shot::of("processor-dark", "hardware/cpu", true)
    },
    // English chosen, on a German Windows: the frame from the other
    // catalogue, its numbers written as in Britain.
    Shot {
        language: Some("en"),
        ..Shot::of("overview-dark-en", "overview", true)
    },
    // The start screen, two seconds into a start whose hour is stuck: four
    // steps done, the hour running (`--mock-boot=stuck`).
    Shot {
        seconds: 2,
        after_ms: 0,
        start: true,
        address: Address {
            scenario: Scenario::Normal,
            start: StartWord::Ok,
            boot: Boot::Stuck,
            history: Tiers::Hour,
            ..Address::PLAIN
        },
        ..Shot::of("start-dark", "overview", true)
    },
    // The connection panel, three and a half seconds after the service went
    // (`--mock-scenario=offline`): past the middle of a second, so that the
    // panel's clock says the same whichever tick its timer had last.
    Shot {
        seconds: 7,
        after_ms: 600,
        address: Address {
            scenario: Scenario::Offline,
            start: StartWord::Ok,
            boot: Boot::Quick,
            history: Tiers::Hour,
            ..Address::PLAIN
        },
        ..Shot::of("offline-dark", "overview", true)
    },
    // "Dienst starten" pressed at six seconds under `--mock-start=failed`, a
    // second and a half before the picture.
    Shot {
        seconds: 6,
        after_ms: 1500,
        address: Address {
            scenario: Scenario::Offline,
            start: StartWord::Failed,
            boot: Boot::Quick,
            history: Tiers::Hour,
            ..Address::PLAIN
        },
        outcome: Some(Outcome::Refused(FailureCode::ElevatedFailed)),
        ..Shot::of("failed-dark", "overview", true)
    },
    // The strip with the log, stored open: its head, and the newest of the
    // lines the made-up service said, at the strip's lower edge.
    Shot {
        strip: true,
        ..Shot::of("strip-dark", "overview", true)
    },
    Shot {
        strip: true,
        ..Shot::of("strip-light", "overview", false)
    },
    // The command palette opened with Ctrl+K at five seconds and "temp"
    // typed: two pages and the temperatures, the first line marked. The box
    // is the palette's, measured in the mock on 2026-10-30: 310, 91.19, 620
    // by 524.98.
    Shot {
        palette: Some("temp"),
        boxes: &[("palette", [310, 91, 930, 617])],
        ..Shot::of("palette-dark", "overview", true)
    },
    // "Befehl kopieren" pressed in the connection panel at seven seconds:
    // the receipt at the lower right, 600 ms later. Its box measured in the
    // mock: 856, 695.88, 360 by 40.13.
    Shot {
        seconds: 7,
        after_ms: 600,
        address: Address {
            scenario: Scenario::Offline,
            start: StartWord::Ok,
            boot: Boot::Quick,
            history: Tiers::Hour,
            ..Address::PLAIN
        },
        copied: true,
        boxes: &[("toast", [856, 695, 1216, 737])],
        ..Shot::of("toast-dark", "overview", true)
    },
    // The window at 150 %, as `--mock-zoom=1.5` opens it:
    // the zoom's button in the status bar, before the strip's. Its box
    // measured in the mock: 1044.78, 733.5, 91.41 by 24.
    Shot {
        zoom: Some(1.5),
        boxes: &[("zoom button", [1044, 733, 1137, 758])],
        ..Shot::of("zoom-dark", "overview", true)
    },
    // The overview's hour, five minutes as the page opens: the two charts
    // in their panels, each with its span and its count in its head, the
    // legends.
    Shot {
        charts: true,
        ..Shot::of("charts-dark", "overview", true)
    },
    Shot {
        charts: true,
        ..Shot::of("charts-light", "overview", false)
    },
    // A Windows contrast theme, in fixed colours (ADR-0218, "Accessibility"):
    // the overview on a dark ground and on a light one, the hour, the curve
    // editor, an empty profile's offers with the recommended one edged
    // (decided on 2026-11-21), and the receipt of "Alles ans BIOS".
    Shot {
        forced: true,
        ..Shot::of("forced-overview-dark", "overview", true)
    },
    Shot {
        forced: true,
        ..Shot::of("forced-overview-light", "overview", false)
    },
    Shot {
        forced: true,
        charts: true,
        ..Shot::of("forced-charts-dark", "overview", true)
    },
    Shot {
        forced: true,
        ..Shot::of("forced-curves-dark", "rules/profiles-and-curves", true)
    },
    Shot {
        forced: true,
        ..Shot::of("forced-curves-light", "rules/profiles-and-curves", false)
    },
    Shot {
        forced: true,
        curves: Some(crate::pages::curve_editor::Pictured::Empty("Leer")),
        ..Shot::of("forced-curves-empty-dark", CURVES, true)
    },
    Shot {
        forced: true,
        curves: Some(crate::pages::curve_editor::Pictured::Empty("Leer")),
        ..Shot::of("forced-curves-empty-light", CURVES, false)
    },
    Shot {
        forced: true,
        after_ms: 600,
        steps: RELEASED,
        released: true,
        boxes: RELEASED_BOXES,
        ..Shot::of("forced-released-dark", "overview", true)
    },
    // The hour, condensed into a band per pixel, with its caption.
    Shot {
        charts: true,
        range: Some(60),
        ..Shot::of("charts-hour-dark", "overview", true)
    },
    // Three hours under `--mock-history=minutes`: the minutes before twenty
    // minutes of readings, their gap and their peak, and the boundary.
    Shot {
        charts: true,
        range: Some(180),
        address: Address {
            scenario: Scenario::Normal,
            start: StartWord::Ok,
            boot: Boot::Quick,
            history: Tiers::Minutes,
            ..Address::PLAIN
        },
        ..Shot::of("charts-minutes-dark", "overview", true)
    },
    // The system state while the emergency rule holds
    // (`--mock-scenario=emergency`).
    Shot {
        address: Address {
            scenario: Scenario::Emergency,
            ..Address::PLAIN
        },
        ..Shot::of("emergency-dark", "overview", true)
    },
    // The processor throttling (`--mock-scenario=throttling`).
    Shot {
        address: Address {
            scenario: Scenario::Throttling,
            ..Address::PLAIN
        },
        ..Shot::of("throttling-dark", "overview", true)
    },
    // A machine with no output at all (`--mock-outputs=none`).
    Shot {
        address: Address {
            outputs: crate::mock::address::OutputsWord::None,
            ..Address::PLAIN
        },
        ..Shot::of("outputs-none-dark", "overview", true)
    },
    // The page at its foot: the drives and the network under the hour.
    Shot {
        bottom: true,
        ..Shot::of("foot-dark", "overview", true)
    },
    // The drives' cards wide enough for their second column beside the
    // ring and its rows - 752.5 px each -, and narrow enough for the ring
    // over its rows - 347.5 px each (asked for on 2026-11-21).
    Shot {
        bottom: true,
        size: vec2(1780.0, 900.0),
        ..Shot::of("foot-wide-dark", "overview", true)
    },
    Shot {
        bottom: true,
        size: vec2(810.0, 900.0),
        ..Shot::of("foot-narrow-dark", "overview", true)
    },
    // The network card with the wireless interface connected (asked for on
    // 2026-11-22): both interfaces a line each, the wireless one with its
    // standard, channel and signal; its hours under the lines in the tile
    // of a window of 1240 and beside them in one of 1780.
    Shot {
        bottom: true,
        address: Address {
            wifi: WifiWord::Connected,
            ..Address::PLAIN
        },
        ..Shot::of("foot-wifi-dark", "overview", true)
    },
    Shot {
        bottom: true,
        size: vec2(1780.0, 900.0),
        address: Address {
            wifi: WifiWord::Connected,
            ..Address::PLAIN
        },
        ..Shot::of("foot-wifi-wide-dark", "overview", true)
    },
    // `--mock-drive=stick`: a USB stick's card - its ring, its rows and what
    // it is doing, nothing else.
    Shot {
        bottom: true,
        address: Address {
            drive: DriveWord::Stick,
            ..Address::PLAIN
        },
        ..Shot::of("foot-stick-dark", "overview", true)
    },
    // The notebook's battery in the band (ADR-0276, `--mock-battery=notebook`),
    // under the warmest reading where the four outputs' cards would lose a
    // column beside it (ADR-0277), dark and light; unplugged with its time
    // left, nearly empty and critical, two batteries, the page under 900
    // px with the parts under one another, and a notebook without outputs,
    // whose loop says one sentence and which has the battery beside the
    // warmest reading.
    Shot {
        address: Address {
            battery: BatteryWord::Notebook,
            ..Address::PLAIN
        },
        ..Shot::of("overview-battery-dark", "overview", true)
    },
    Shot {
        address: Address {
            battery: BatteryWord::Notebook,
            ..Address::PLAIN
        },
        ..Shot::of("overview-battery-light", "overview", false)
    },
    Shot {
        address: Address {
            battery: BatteryWord::Discharging,
            ..Address::PLAIN
        },
        ..Shot::of("overview-battery-discharging-dark", "overview", true)
    },
    Shot {
        address: Address {
            battery: BatteryWord::Critical,
            ..Address::PLAIN
        },
        ..Shot::of("overview-battery-critical-dark", "overview", true)
    },
    Shot {
        address: Address {
            battery: BatteryWord::Two,
            ..Address::PLAIN
        },
        ..Shot::of("overview-battery-two-dark", "overview", true)
    },
    Shot {
        size: vec2(1000.0, 760.0),
        address: Address {
            battery: BatteryWord::Discharging,
            ..Address::PLAIN
        },
        ..Shot::of("overview-battery-narrow-dark", "overview", true)
    },
    Shot {
        address: Address {
            battery: BatteryWord::Discharging,
            outputs: crate::mock::address::OutputsWord::None,
            ..Address::PLAIN
        },
        ..Shot::of("overview-battery-bare-dark", "overview", true)
    },
    // The sensors page as it opens: the tree, its devices open and the
    // kinds of a device with several folded.
    Shot::of("sensors-dark", "sensors", true),
    Shot::of("sensors-light", "sensors", false),
    // At its foot: the last devices, the custom sensor, the detail's card.
    Shot {
        bottom: true,
        ..Shot::of("sensors-foot-dark", "sensors", true)
    },
    // `--mock-usb=cooler` at the foot: the Kraken's device, and the GRID+ as
    // the line of what is not read.
    Shot {
        bottom: true,
        address: Address {
            usb: crate::mock::address::UsbWord::Cooler,
            ..Address::PLAIN
        },
        ..Shot::of("sensors-usb-dark", "sensors", true)
    },
    // The custom sensor at the foot picked: its row marked, and the
    // detail's card with its reading, its hour and the three numbers.
    Shot {
        bottom: true,
        picked: Some("custom/cpu-avg"),
        ..Shot::of("sensors-picked-dark", "sensors", true)
    },
    // The events page as it opens: nothing to report, the counts with the
    // dash of a tier the service keeps no lines of, the two occasions of
    // the hour before and the folder of the log.
    // The boxes are the cards and the folder's line, measured in the mock on
    // 2026-10-31.
    Shot {
        boxes: EVENTS_BOXES,
        ..Shot::of("events-dark", "events", true)
    },
    Shot {
        boxes: EVENTS_BOXES,
        ..Shot::of("events-light", "events", false)
    },
    // `--mock-source=still`: the notice that SYSTIN stands still, a warning.
    Shot {
        address: Address {
            source: crate::mock::address::SourceWord::Still,
            ..Address::PLAIN
        },
        boxes: &[
            ("state card", [232, 140, 1209, 222]),
            ("events card", [232, 233, 1209, 401]),
            ("folder", [232, 412, 648, 437]),
        ],
        ..Shot::of("events-still-dark", "events", true)
    },
    // `--mock-scenario=emergency`: the rule's hold, still running, and its
    // banner over the page.
    Shot {
        address: Address {
            scenario: Scenario::Emergency,
            ..Address::PLAIN
        },
        boxes: &[
            ("state card", [232, 228, 1209, 310]),
            ("events card", [232, 321, 1209, 490]),
            ("folder", [232, 501, 648, 526]),
        ],
        ..Shot::of("events-emergency-dark", "events", true)
    },
    Shot {
        boxes: PROCESSOR_BOXES,
        ..Shot::of("processor-light", "hardware/cpu", false)
    },
    // The processor's particulars in their sheet, opened by the badge after
    // the name (ADR-0285): the quad-core's, and the made-up AMD's with its
    // code name from the SMU's table.
    Shot {
        sheet: Some(|words| words.particulars_open()),
        ..Shot::of("processor-particulars-dark", "hardware/cpu", true)
    },
    Shot {
        sheet: Some(|words| words.particulars_open()),
        address: Address {
            cpu: CpuWord::Amd,
            ..Address::PLAIN
        },
        ..Shot::of("processor-particulars-amd-light", "hardware/cpu", false)
    },
    // At its foot: the hour, the strip at the foot and the programs that use
    // the processor most, measuring at the first answer.
    Shot {
        bottom: true,
        ..Shot::of("processor-foot-dark", "hardware/cpu", true)
    },
    // `--mock-cpu=amd` at its foot: each core's power first, the requested
    // voltage, the regulator's two, and the chiplets' card beside the
    // programs.
    Shot {
        bottom: true,
        address: Address {
            cpu: CpuWord::Amd,
            ..Address::PLAIN
        },
        ..Shot::of("processor-amd-dark", "hardware/cpu", true)
    },
    // `--mock-cpu=i9`: sixteen cores in each group, the clock's rows with their
    // classes.
    Shot {
        address: Address {
            cpu: CpuWord::I9,
            ..Address::PLAIN
        },
        ..Shot::of("processor-i9-dark", "hardware/cpu", true)
    },
    // `--mock-telemetry=mtl` at its foot: the NPU's field and the telemetry's
    // strip with its regions.
    Shot {
        bottom: true,
        address: Address {
            telemetry: TelemetryWord::Mtl,
            ..Address::PLAIN
        },
        ..Shot::of("processor-mtl-dark", "hardware/cpu", true)
    },
    // `--mock-power=switches`: the power mode's badge in the head and its
    // switches across the hours of the fields.
    Shot {
        address: Address {
            power: PowerWord::Switches,
            ..Address::PLAIN
        },
        boxes: PROCESSOR_BOXES,
        ..Shot::of("processor-switches-dark", "hardware/cpu", true)
    },
    // The groups as bands, chosen by the switch over them; the Core i9's
    // sixteen lanes and the clock's classes in a caption under its band.
    Shot {
        bands: true,
        boxes: PROCESSOR_BOXES,
        ..Shot::of("processor-bands-dark", "hardware/cpu", true)
    },
    Shot {
        bands: true,
        address: Address {
            cpu: CpuWord::I9,
            ..Address::PLAIN
        },
        ..Shot::of("processor-bands-i9-dark", "hardware/cpu", true)
    },
    // A graphics unit's page as it opens, dark and light: the card with its
    // temperature, its fan, its load and its clock, the engines beside the
    // memory, the coolers beside the other sensors; and at its foot, the
    // hour, the strip and the last line.
    Shot {
        boxes: GRAPHICS_BOXES,
        ..Shot::of("graphics-dark", "hardware/gpu/0", true)
    },
    Shot {
        boxes: GRAPHICS_BOXES,
        ..Shot::of("graphics-light", "hardware/gpu/0", false)
    },
    Shot {
        bottom: true,
        ..Shot::of("graphics-foot-dark", "hardware/gpu/0", true)
    },
    // `--mock-graphics=integrated` with `--mock-telemetry=mtl`: the graphics
    // in the processor, its eight engines and the rested ones as one line,
    // its memory, and the processor's telemetry of its die as a group of its
    // own; at its foot the power module and the library in the strip.
    Shot {
        address: Address {
            graphics: GraphicsWord::Integrated,
            telemetry: TelemetryWord::Mtl,
            ..Address::PLAIN
        },
        ..Shot::of("graphics-integrated-dark", "hardware/gpu/0", true)
    },
    Shot {
        bottom: true,
        address: Address {
            graphics: GraphicsWord::Integrated,
            telemetry: TelemetryWord::Mtl,
            ..Address::PLAIN
        },
        ..Shot::of("graphics-integrated-foot-dark", "hardware/gpu/0", true)
    },
    // `--mock-graphics=passive` at its foot: the cooler without a speed sensor
    // and the line under its rows.
    Shot {
        bottom: true,
        address: Address {
            graphics: GraphicsWord::Passive,
            ..Address::PLAIN
        },
        ..Shot::of("graphics-passive-dark", "hardware/gpu/0", true)
    },
    // `--mock-graphics=gtx1650`: "Gerät ungeprüft" in the head; at its foot
    // "Schreiben nachweisen" under the cooler's rows and "Drosselt ab
    // 83 °C" in the strip.
    Shot {
        boxes: GRAPHICS_BOXES,
        address: Address {
            graphics: GraphicsWord::Gtx1650,
            ..Address::PLAIN
        },
        ..Shot::of("graphics-gtx-dark", "hardware/gpu/0", true)
    },
    Shot {
        bottom: true,
        address: Address {
            graphics: GraphicsWord::Gtx1650,
            ..Address::PLAIN
        },
        ..Shot::of("graphics-gtx-foot-dark", "hardware/gpu/0", true)
    },
    // The memory page as it opens, dark and light: the head, the three
    // numbers one under the other, the ring and the promise; and at its
    // foot, the programs and the hour.
    Shot {
        boxes: MEMORY_BOXES,
        ..Shot::of("memory-dark", "hardware/memory", true)
    },
    Shot {
        boxes: MEMORY_BOXES,
        ..Shot::of("memory-light", "hardware/memory", false)
    },
    Shot {
        bottom: true,
        ..Shot::of("memory-foot-dark", "hardware/memory", true)
    },
    // The whole page at once, in a window as tall as it: every part in
    // the place it has as the page opens.
    Shot {
        size: vec2(1240.0, 1800.0),
        ..Shot::of("memory-whole-dark", "hardware/memory", true)
    },
    // `--mock-cpu=amd`, in a window tall enough for the modules: the Ryzen
    // machine's Corsair sticks, their maker by the part number.
    Shot {
        size: vec2(1240.0, 1000.0),
        address: Address {
            cpu: CpuWord::Amd,
            ..Address::PLAIN
        },
        ..Shot::of("memory-amd-dark", "hardware/memory", true)
    },
    // `--mock-telemetry=mtl`: the DRAM's temperature and the four throughputs
    // under the modules' temperatures.
    Shot {
        size: vec2(1240.0, 1100.0),
        address: Address {
            telemetry: TelemetryWord::Mtl,
            ..Address::PLAIN
        },
        ..Shot::of("memory-mtl-dark", "hardware/memory", true)
    },
    // `--mock-service=older`: in use and available alone, no modules, and the
    // sentence where the programs would stand.
    Shot {
        size: vec2(1240.0, 1000.0),
        address: Address {
            service: ServiceWord::Older,
            ..Address::PLAIN
        },
        ..Shot::of("memory-older-dark", "hardware/memory", true)
    },
    // The widest card, from 1400 px of the page: the three numbers abreast,
    // the left column of 340 px, the programs beside the breakdown.
    Shot {
        size: vec2(1700.0, 900.0),
        ..Shot::of("memory-wide-dark", "hardware/memory", true)
    },
    // The drives' page as it opens, dark and light: the NVMe drive's head,
    // its four counters and what is now; at its foot, the card reader
    // without a medium; the whole page in a window as tall as it.
    Shot {
        boxes: DRIVES_BOXES,
        ..Shot::of("drives-dark", "hardware/drives", true)
    },
    Shot {
        boxes: DRIVES_BOXES,
        ..Shot::of("drives-light", "hardware/drives", false)
    },
    Shot {
        bottom: true,
        ..Shot::of("drives-foot-dark", "hardware/drives", true)
    },
    Shot {
        size: vec2(1240.0, 2490.0),
        ..Shot::of("drives-whole-dark", "hardware/drives", true)
    },
    // Each `--mock-drive=` word, the whole page: the Samsung SSD 830 named by
    // its maker's profile (ADR-0162); the hard disk asleep, pending sectors
    // counted, and never read (ADR-0166).
    Shot {
        size: vec2(1240.0, 2780.0),
        address: Address {
            drive: DriveWord::Samsung,
            ..Address::PLAIN
        },
        ..Shot::of("drives-samsung-dark", "hardware/drives", true)
    },
    Shot {
        size: vec2(1240.0, 2470.0),
        address: Address {
            drive: DriveWord::Asleep,
            ..Address::PLAIN
        },
        ..Shot::of("drives-asleep-dark", "hardware/drives", true)
    },
    Shot {
        size: vec2(1240.0, 2490.0),
        address: Address {
            drive: DriveWord::Pending,
            ..Address::PLAIN
        },
        ..Shot::of("drives-pending-dark", "hardware/drives", true)
    },
    Shot {
        size: vec2(1240.0, 1860.0),
        address: Address {
            drive: DriveWord::Protected,
            ..Address::PLAIN
        },
        ..Shot::of("drives-protected-dark", "hardware/drives", true)
    },
    // The cards in two columns, from 1000 px of the page: the wear on the
    // left, the table, what is now and the partitions on the right.
    Shot {
        size: vec2(1700.0, 2100.0),
        ..Shot::of("drives-wide-dark", "hardware/drives", true)
    },
    // The network page as it opens, dark and light: the wired card's head,
    // its two rates and its bars and rows; the whole page with the wireless
    // interface connected, and with its standard withheld (ADR-0157).
    Shot {
        boxes: NETWORK_BOXES,
        ..Shot::of("network-dark", "hardware/network", true)
    },
    Shot {
        boxes: NETWORK_BOXES,
        ..Shot::of("network-light", "hardware/network", false)
    },
    Shot {
        size: vec2(1240.0, 2100.0),
        address: Address {
            wifi: WifiWord::Connected,
            ..Address::PLAIN
        },
        ..Shot::of("network-connected-dark", "hardware/network", true)
    },
    Shot {
        size: vec2(1240.0, 2100.0),
        address: Address {
            wifi: WifiWord::Withheld,
            ..Address::PLAIN
        },
        ..Shot::of("network-withheld-dark", "hardware/network", true)
    },
    // The page of the wireless card (ADR-0278), in front of a search that
    // is already done: the fifteen networks of the made-up neighbourhood,
    // the picture of the band our own connection is in, and the list under
    // it. And the refusal, which is the state the page has to draw a way
    // out of - location off in Windows.
    Shot {
        size: vec2(1240.0, 1500.0),
        address: Address {
            wifi: WifiWord::Connected,
            ..Address::PLAIN
        },
        searched: true,
        ..Shot::of("wireless-dark", "hardware/wireless", true)
    },
    Shot {
        size: vec2(1240.0, 1500.0),
        address: Address {
            wifi: WifiWord::Connected,
            ..Address::PLAIN
        },
        searched: true,
        ..Shot::of("wireless-light", "hardware/wireless", false)
    },
    // The same page with a row picked: the one reading of this page
    // that needs the picture and the list to say the same thing - the
    // key, the ring on the shape, the mark on the row and the box under
    // the table (ADR-0281, ADR-0282). The eleventh is our own.
    Shot {
        size: vec2(1240.0, 1500.0),
        address: Address {
            wifi: WifiWord::Connected,
            ..Address::PLAIN
        },
        searched: true,
        wifi_pick: Some(10),
        ..Shot::of("wireless-picked-light", "hardware/wireless", false)
    },
    Shot {
        size: vec2(1240.0, 900.0),
        address: Address {
            wifi: WifiWord::Withheld,
            ..Address::PLAIN
        },
        searched: true,
        ..Shot::of("wireless-withheld-dark", "hardware/wireless", true)
    },
    // The battery's page with the notebook's battery on mains, dark and
    // light; the whole page unplugged, and with a battery in no unit
    // (ADR-0186).
    Shot {
        boxes: BATTERY_BOXES,
        address: Address {
            battery: BatteryWord::Notebook,
            ..Address::PLAIN
        },
        ..Shot::of("battery-page-dark", "hardware/battery", true)
    },
    Shot {
        boxes: BATTERY_BOXES,
        address: Address {
            battery: BatteryWord::Notebook,
            ..Address::PLAIN
        },
        ..Shot::of("battery-page-light", "hardware/battery", false)
    },
    Shot {
        size: vec2(1240.0, 1000.0),
        address: Address {
            battery: BatteryWord::Discharging,
            ..Address::PLAIN
        },
        ..Shot::of("battery-discharging-dark", "hardware/battery", true)
    },
    Shot {
        size: vec2(1240.0, 1000.0),
        address: Address {
            battery: BatteryWord::Relative,
            ..Address::PLAIN
        },
        ..Shot::of("battery-relative-dark", "hardware/battery", true)
    },
    // The curve editor, as it opens on the first curve (ADR-0275): the
    // boxes are the tabs, the curves' cards down to the status bar, and
    // beside them the editor's bar over the curve, its findings and its
    // surface down to the status bar.
    Shot {
        boxes: CURVE_BOXES,
        ..Shot::of("curves-dark", "rules/profiles-and-curves", true)
    },
    Shot {
        boxes: CURVE_BOXES,
        ..Shot::of("curves-light", "rules/profiles-and-curves", false)
    },
    // A stored curve that falls as it gets warmer (ADR-0146): one card
    // more, in the fourth row with the last, the editor as it opens.
    Shot {
        address: Address {
            curve: CurveWord::Falling,
            ..Shot::of("", "", true).address
        },
        boxes: CURVE_BOXES,
        ..Shot::of("curves-falling-dark", "rules/profiles-and-curves", true)
    },
    // A point moved: the bar for open changes over the page, the cards and
    // the editor 53.39 px lower.
    Shot {
        nudged: true,
        boxes: &[
            ("tabs", [232, 68, 1209, 99]),
            ("changes", [232, 110, 1209, 152]),
            ("cards", [232, 164, 623, 730]),
            ("head", [635, 164, 1209, 283]),
            ("findings", [635, 295, 1209, 374]),
            ("surface", [635, 386, 1209, 730]),
        ],
        ..Shot::of("curves-changed-dark", "rules/profiles-and-curves", true)
    },
    // The settings of each kind the made-up profiles hold, every section
    // open and whole, under the graph and the table of points where the
    // kind has them (ADR-0275): the graph with its band and its limits, a
    // linear curve, a mix, a fixed curve, the trigger of "Ausgewogen"; and
    // the graph read as an auto curve and as a sync curve, which no profile
    // holds. The box is the panel of the settings, measured in the mock on
    // 2026-11-21.
    Shot {
        size: KIND_SIZE,
        unfolded: true,
        boxes: &[("settings", [635, 1035, 1209, 1936])],
        ..Shot::of("curves-graph-dark", "rules/profiles-and-curves", true)
    },
    Shot {
        size: KIND_SIZE,
        unfolded: true,
        curve: Some("gpu-air"),
        boxes: &[("settings", [635, 605, 1209, 1379])],
        ..Shot::of("curves-linear-dark", "rules/profiles-and-curves", true)
    },
    Shot {
        size: KIND_SIZE,
        unfolded: true,
        curve: Some("case-or-gpu"),
        boxes: &[("settings", [635, 300, 1209, 1033])],
        ..Shot::of("curves-mix-dark", "rules/profiles-and-curves", true)
    },
    Shot {
        size: KIND_SIZE,
        unfolded: true,
        curve: Some("fixed-45-leise"),
        boxes: &[("settings", [635, 605, 1209, 1268])],
        ..Shot::of("curves-flat-dark", "rules/profiles-and-curves", true)
    },
    Shot {
        size: KIND_SIZE,
        unfolded: true,
        curve: Some("render"),
        boxes: &[("settings", [635, 655, 1209, 1590])],
        ..Shot::of("curves-trigger-dark", "rules/profiles-and-curves", true)
    },
    Shot {
        size: KIND_SIZE,
        unfolded: true,
        kind: Some("auto"),
        boxes: &[("settings", [635, 749, 1209, 1675])],
        ..Shot::of("curves-auto-dark", "rules/profiles-and-curves", true)
    },
    Shot {
        size: KIND_SIZE,
        unfolded: true,
        kind: Some("sync"),
        boxes: &[("settings", [635, 353, 1209, 1059])],
        ..Shot::of("curves-sync-dark", "rules/profiles-and-curves", true)
    },
    // A custom sensor on the workbench: its bar in the editor's place, the
    // definition over what it does now - one under the other, the editor
    // narrower than `SENSOR_ABREAST_FROM` -, and the custom sensors' cards
    // under the curves', its card marked.
    Shot {
        size: KIND_SIZE,
        sensor: Some("custom/cpu-avg"),
        boxes: &[
            ("cards", [232, 110, 623, 750]),
            ("custom sensors", [232, 762, 623, 858]),
            ("head", [635, 110, 1209, 193]),
            ("definition", [635, 205, 1209, 398]),
            ("now and users", [635, 410, 1209, 696]),
        ],
        ..Shot::of("curves-custom-dark", "rules/profiles-and-curves", true)
    },
    // The first curve with two more fans put on it by "+": three fans with
    // their state, the bar for open changes, their tags on its card; every
    // section open, the limits of each fan.
    Shot {
        size: KIND_SIZE,
        unfolded: true,
        fans: &["lpc/nct6779d/control/2", "lpc/nct6779d/control/4"],
        boxes: &[
            ("changes", [232, 110, 1209, 152]),
            ("settings", [635, 1089, 1209, 2495]),
        ],
        ..Shot::of("curves-fans-dark", "rules/profiles-and-curves", true)
    },
    // The curve editor's menus and dialogues, each opened once the page
    // stands: the menu of the running profile's tab, of "+" over the list and
    // of the first curve, dark, light and in English; "+ Profil"'s dialogue,
    // the first curve copied into another profile and the question before it
    // goes, the same three ways; a curve copied from another profile; the
    // question before "Ausgewogen" goes; an empty profile with its offers.
    Shot {
        curves: Some(CURVES_TAB_MENU),
        boxes: TAB_MENU_BOXES,
        ..Shot::of("curves-tab-menu-dark", CURVES, true)
    },
    Shot {
        curves: Some(CURVES_TAB_MENU),
        boxes: TAB_MENU_BOXES,
        ..Shot::of("curves-tab-menu-light", CURVES, false)
    },
    Shot {
        curves: Some(CURVES_TAB_MENU),
        language: Some("en"),
        boxes: TAB_MENU_BOXES_EN,
        ..Shot::of("curves-tab-menu-dark-en", CURVES, true)
    },
    Shot {
        curves: Some(CURVES_ADD_MENU),
        boxes: ADD_MENU_BOXES,
        ..Shot::of("curves-add-menu-dark", CURVES, true)
    },
    Shot {
        curves: Some(CURVES_ADD_MENU),
        boxes: ADD_MENU_BOXES,
        ..Shot::of("curves-add-menu-light", CURVES, false)
    },
    Shot {
        curves: Some(CURVES_ADD_MENU),
        language: Some("en"),
        boxes: ADD_MENU_BOXES,
        ..Shot::of("curves-add-menu-dark-en", CURVES, true)
    },
    Shot {
        curves: Some(CURVES_ROW_MENU),
        boxes: ROW_MENU_BOXES,
        ..Shot::of("curves-row-menu-dark", CURVES, true)
    },
    Shot {
        curves: Some(CURVES_ROW_MENU),
        boxes: ROW_MENU_BOXES,
        ..Shot::of("curves-row-menu-light", CURVES, false)
    },
    Shot {
        curves: Some(CURVES_ROW_MENU),
        language: Some("en"),
        boxes: ROW_MENU_BOXES,
        ..Shot::of("curves-row-menu-dark-en", CURVES, true)
    },
    Shot {
        curves: Some(crate::pages::curve_editor::Pictured::ProfileNew),
        boxes: PROFILE_NEW_BOXES,
        ..Shot::of("profile-new-dark", CURVES, true)
    },
    Shot {
        curves: Some(crate::pages::curve_editor::Pictured::ProfileNew),
        boxes: PROFILE_NEW_BOXES,
        ..Shot::of("profile-new-light", CURVES, false)
    },
    Shot {
        curves: Some(crate::pages::curve_editor::Pictured::ProfileNew),
        language: Some("en"),
        boxes: PROFILE_NEW_BOXES,
        ..Shot::of("profile-new-dark-en", CURVES, true)
    },
    Shot {
        curves: Some(crate::pages::curve_editor::Pictured::CopyTo),
        boxes: COPY_TO_BOXES,
        ..Shot::of("curve-copy-dark", CURVES, true)
    },
    Shot {
        curves: Some(crate::pages::curve_editor::Pictured::CopyTo),
        boxes: COPY_TO_BOXES,
        ..Shot::of("curve-copy-light", CURVES, false)
    },
    Shot {
        curves: Some(crate::pages::curve_editor::Pictured::CopyTo),
        language: Some("en"),
        boxes: COPY_TO_BOXES,
        ..Shot::of("curve-copy-dark-en", CURVES, true)
    },
    Shot {
        curves: Some(crate::pages::curve_editor::Pictured::DeleteCurve),
        boxes: DELETE_CURVE_BOXES,
        ..Shot::of("delete-curve-dark", CURVES, true)
    },
    Shot {
        curves: Some(crate::pages::curve_editor::Pictured::DeleteCurve),
        boxes: DELETE_CURVE_BOXES,
        ..Shot::of("delete-curve-light", CURVES, false)
    },
    Shot {
        curves: Some(crate::pages::curve_editor::Pictured::DeleteCurve),
        language: Some("en"),
        boxes: DELETE_CURVE_BOXES,
        ..Shot::of("delete-curve-dark-en", CURVES, true)
    },
    Shot {
        curves: Some(crate::pages::curve_editor::Pictured::CopyFrom),
        boxes: &[("dialog", [400, 256, 840, 504])],
        ..Shot::of("curve-copy-from-dark", CURVES, true)
    },
    Shot {
        curves: Some(crate::pages::curve_editor::Pictured::DeleteProfile(
            "ausgewogen",
        )),
        boxes: &[("dialog", [410, 294, 830, 466])],
        ..Shot::of("delete-profile-dark", CURVES, true)
    },
    // The empty profile, dark and light: in the editor's place beside the cards
    // (ADR-0275), its head, the offers as cards and "Hier regelbar" under them;
    // in a window of 1000 px, on a page below 900 px, the cards over the start
    // page; on a machine with no output (`--mock-outputs=none`); on one whose
    // outputs are only read (`--mock-outputs=readonly`), and on one whose
    // board's chip is not proven (`--mock-writing=unproven`), each output's tag
    // beside its name (decided on 2026-11-21).
    Shot {
        curves: Some(crate::pages::curve_editor::Pictured::Empty("Leer")),
        boxes: EMPTY_BOXES,
        ..Shot::of("curves-empty-dark", CURVES, true)
    },
    Shot {
        curves: Some(crate::pages::curve_editor::Pictured::Empty("Leer")),
        boxes: EMPTY_BOXES,
        ..Shot::of("curves-empty-light", CURVES, false)
    },
    Shot {
        curves: Some(crate::pages::curve_editor::Pictured::Empty("Leer")),
        size: vec2(1000.0, 1400.0),
        ..Shot::of("curves-empty-narrow-dark", CURVES, true)
    },
    Shot {
        curves: Some(crate::pages::curve_editor::Pictured::Empty("Leer")),
        address: Address {
            outputs: crate::mock::address::OutputsWord::None,
            ..Address::PLAIN
        },
        ..Shot::of("curves-empty-none-dark", CURVES, true)
    },
    Shot {
        curves: Some(crate::pages::curve_editor::Pictured::Empty("Leer")),
        address: Address {
            outputs: crate::mock::address::OutputsWord::ReadOnly,
            ..Address::PLAIN
        },
        size: vec2(1240.0, 1100.0),
        ..Shot::of("curves-empty-readonly-dark", CURVES, true)
    },
    Shot {
        curves: Some(crate::pages::curve_editor::Pictured::Empty("Leer")),
        address: UNPROVEN,
        size: vec2(1240.0, 1100.0),
        ..Shot::of("curves-empty-unproven-dark", CURVES, true)
    },
    // The page "Ausgänge" as it opens, dark and light: the head with "Alles
    // ans BIOS", the picture "Signalweg" with its three lanes and its lines;
    // at its foot, the rows of the outputs.
    Shot {
        boxes: CONTROL_BOXES,
        ..Shot::of("control-dark", "rules/outputs", true)
    },
    Shot {
        boxes: CONTROL_BOXES,
        ..Shot::of("control-light", "rules/outputs", false)
    },
    Shot {
        bottom: true,
        ..Shot::of("control-foot-dark", "rules/outputs", true)
    },
    // `--mock-usb=firmware` at the foot: the Kraken X of another firmware,
    // its pump and fans marked "Andere Firmware" (ADR-0288).
    Shot {
        bottom: true,
        address: Address {
            usb: crate::mock::address::UsbWord::Firmware,
            ..Address::PLAIN
        },
        ..Shot::of("control-firmware-dark", "rules/outputs", true)
    },
    // The first output's row opened, the whole page in a window as tall as
    // it: its hour, "Bedienen", "Verhalten" beside "Alles dazu".
    Shot {
        size: vec2(1240.0, 2160.0),
        ..Shot::of(
            "control-open-dark",
            "rules/outputs?open=lpc%2Fnct6779d%2Fcontrol%2F0",
            true,
        )
    },
    // The switches, the whole page: an unproven chip's marks and "Erst
    // kalibrieren" (`--mock-writing=unproven`); the question before a chip
    // behind an EC window is taken over and "Wartet auf Zustimmung"
    // (`--mock-writing=ec`); "Sensor unplausibel" on the front case fan
    // (`--mock-board=implausible`, ADR-0206); outputs none of them writable,
    // and no head (`--mock-outputs=readonly`).
    Shot {
        size: vec2(1240.0, 1420.0),
        address: Address {
            writing: crate::mock::address::WritingWord::Unproven,
            ..Address::PLAIN
        },
        ..Shot::of("control-unproven-dark", "rules/outputs", true)
    },
    Shot {
        size: vec2(1240.0, 1540.0),
        address: Address {
            writing: crate::mock::address::WritingWord::Ec,
            ..Address::PLAIN
        },
        ..Shot::of("control-ec-dark", "rules/outputs", true)
    },
    Shot {
        size: vec2(1240.0, 1420.0),
        address: Address {
            board: BoardWord::Implausible,
            ..Address::PLAIN
        },
        ..Shot::of("control-implausible-dark", "rules/outputs", true)
    },
    Shot {
        size: vec2(1240.0, 1420.0),
        address: Address {
            outputs: crate::mock::address::OutputsWord::ReadOnly,
            ..Address::PLAIN
        },
        ..Shot::of("control-readonly-dark", "rules/outputs", true)
    },
    // The service's page: as it opens, dark and light; the whole page in a
    // window as tall as it; its foot; and what the made-up Windows says under
    // each word of `--mock-service=` that changes the band or the card
    // "Betrieb".
    Shot {
        boxes: SERVICE_BOXES,
        ..Shot::of("service-dark", "system/service", true)
    },
    Shot {
        boxes: SERVICE_BOXES,
        ..Shot::of("service-light", "system/service", false)
    },
    Shot {
        size: vec2(1240.0, 1400.0),
        boxes: SERVICE_WHOLE_BOXES,
        ..Shot::of("service-whole-dark", "system/service", true)
    },
    Shot {
        bottom: true,
        ..Shot::of("service-foot-dark", "system/service", true)
    },
    Shot {
        boxes: SERVICE_BOXES,
        address: Address {
            service: ServiceWord::Missing,
            ..Address::PLAIN
        },
        ..Shot::of("service-missing-dark", "system/service", true)
    },
    Shot {
        boxes: SERVICE_BOXES,
        address: Address {
            service: ServiceWord::Console,
            ..Address::PLAIN
        },
        ..Shot::of("service-console-dark", "system/service", true)
    },
    Shot {
        boxes: SERVICE_BOXES,
        address: Address {
            service: ServiceWord::Older,
            ..Address::PLAIN
        },
        ..Shot::of("service-older-dark", "system/service", true)
    },
    Shot {
        boxes: SERVICE_BOXES,
        address: Address {
            service: ServiceWord::Manual,
            ..Address::PLAIN
        },
        ..Shot::of("service-manual-dark", "system/service", true)
    },
    Shot {
        boxes: SERVICE_BOXES,
        address: Address {
            service: ServiceWord::Disabled,
            ..Address::PLAIN
        },
        ..Shot::of("service-disabled-dark", "system/service", true)
    },
    Shot {
        boxes: SERVICE_BOXES,
        address: Address {
            service: ServiceWord::Unknown,
            ..Address::PLAIN
        },
        ..Shot::of("service-unknown-dark", "system/service", true)
    },
    // The log page as it opens, dark and light; the list narrowed by a
    // word typed into the search; the newest line pressed in the strip, the
    // page opened on it; and the same in a window wide enough for the line
    // to stand beside the list.
    Shot {
        boxes: LOGS_BOXES,
        ..Shot::of("logs-dark", "system/logs", true)
    },
    Shot {
        boxes: LOGS_BOXES,
        ..Shot::of("logs-light", "system/logs", false)
    },
    Shot {
        boxes: LOGS_BOXES,
        search: Some("profil"),
        ..Shot::of("logs-search-dark", "system/logs", true)
    },
    Shot {
        boxes: LOGS_HANDED_BOXES,
        handover: true,
        ..Shot::of("logs-handover-dark", "overview", true)
    },
    Shot {
        size: vec2(1440.0, 900.0),
        boxes: LOGS_WIDE_BOXES,
        handover: true,
        ..Shot::of("logs-wide-dark", "overview", true)
    },
    // The settings page, its first part: as it opens, dark and light; the
    // whole page in a window as tall as it; its foot; in English; with the
    // right "Verwalten", and with "Eigene Werte" pressed; and in a window
    // wide enough for two columns.
    Shot {
        boxes: SETTINGS_BOXES,
        ..Shot::of("settings-dark", "settings", true)
    },
    Shot {
        boxes: SETTINGS_BOXES,
        ..Shot::of("settings-light", "settings", false)
    },
    Shot {
        size: vec2(1240.0, 2400.0),
        boxes: SETTINGS_WHOLE_BOXES,
        ..Shot::of("settings-whole-dark", "settings", true)
    },
    Shot {
        bottom: true,
        ..Shot::of("settings-foot-dark", "settings", true)
    },
    Shot {
        language: Some("en"),
        boxes: SETTINGS_BOXES,
        ..Shot::of("settings-english-dark", "settings", true)
    },
    Shot {
        size: vec2(1240.0, 1500.0),
        address: Address {
            rights: RightsWord::Manage,
            ..Address::PLAIN
        },
        boxes: SETTINGS_MANAGE_BOXES,
        ..Shot::of("settings-manage-dark", "settings", true)
    },
    Shot {
        size: vec2(1240.0, 1500.0),
        address: Address {
            rights: RightsWord::Manage,
            ..Address::PLAIN
        },
        own: true,
        boxes: SETTINGS_OWN_BOXES,
        ..Shot::of("settings-own-dark", "settings", true)
    },
    Shot {
        size: vec2(1700.0, 1500.0),
        boxes: SETTINGS_WIDE_BOXES,
        ..Shot::of("settings-wide-dark", "settings", true)
    },
    // The settings page's second part: each switch's card where the made-up
    // machine offers it, the program allowed, the embedded controller
    // switched on with "Verwalten", and the detailed report running and
    // shown.
    Shot {
        size: vec2(1240.0, 1600.0),
        address: Address {
            cpu: CpuWord::Amd,
            ..Address::PLAIN
        },
        boxes: SETTINGS_SWITCH_BOXES,
        ..Shot::of("settings-amd-dark", "settings", true)
    },
    Shot {
        size: vec2(1240.0, 1600.0),
        address: Address {
            ec: crate::mock::address::EcWord::Asus,
            ..Address::PLAIN
        },
        boxes: SETTINGS_SWITCH_BOXES,
        ..Shot::of("settings-ec-dark", "settings", true)
    },
    Shot {
        size: vec2(1240.0, 1600.0),
        address: Address {
            notebook: crate::mock::address::NotebookWord::AsusUnlisted,
            ..Address::PLAIN
        },
        boxes: SETTINGS_SWITCH_BOXES,
        ..Shot::of("settings-notebook-dark", "settings", true)
    },
    Shot {
        size: vec2(1240.0, 1400.0),
        seconds: 10,
        address: Address {
            external: crate::mock::address::ExternalWord::Asks,
            ..Address::PLAIN
        },
        steps: &[crate::mock::Step::Allow],
        boxes: SETTINGS_PROGRAM_BOXES,
        ..Shot::of("settings-external-dark", "settings", true)
    },
    Shot {
        size: vec2(1240.0, 1600.0),
        seconds: 7,
        address: Address {
            rights: RightsWord::Manage,
            ec: crate::mock::address::EcWord::Asus,
            ..Address::PLAIN
        },
        steps: &[crate::mock::Step::Switch("embedded_controller")],
        boxes: SETTINGS_SWITCHED_BOXES,
        ..Shot::of("settings-switched-dark", "settings", true)
    },
    Shot {
        bottom: true,
        detailed: Some(DetailedShot::Running(2.1)),
        boxes: SETTINGS_RUNNING_BOXES,
        ..Shot::of("settings-running-dark", "settings", true)
    },
    Shot {
        detailed: Some(DetailedShot::Shown),
        boxes: SETTINGS_SHOWN_BOXES,
        ..Shot::of("settings-shown-dark", "settings", true)
    },
    // The info page: as it opens, dark and light; the whole page in a window
    // as tall as it; its foot; in English; under a service older than the
    // window; with a command line that names no build and with one older than
    // the window; and two cards side by side at 1700.
    Shot {
        boxes: INFO_BOXES,
        ..Shot::of("info-dark", "system/info", true)
    },
    Shot {
        boxes: INFO_BOXES,
        ..Shot::of("info-light", "system/info", false)
    },
    Shot {
        size: vec2(1240.0, 1900.0),
        boxes: INFO_WHOLE_BOXES,
        ..Shot::of("info-whole-dark", "system/info", true)
    },
    Shot {
        bottom: true,
        ..Shot::of("info-foot-dark", "system/info", true)
    },
    Shot {
        language: Some("en"),
        ..Shot::of("info-english-dark", "system/info", true)
    },
    Shot {
        size: vec2(1240.0, 1900.0),
        address: Address {
            service: ServiceWord::Older,
            ..Address::PLAIN
        },
        boxes: INFO_OLDER_BOXES,
        ..Shot::of("info-older-dark", "system/info", true)
    },
    Shot {
        address: Address {
            cli: crate::mock::address::CliWord::Missing,
            ..Address::PLAIN
        },
        boxes: INFO_BOXES,
        ..Shot::of("info-cli-missing-dark", "system/info", true)
    },
    Shot {
        address: Address {
            cli: crate::mock::address::CliWord::Older,
            ..Address::PLAIN
        },
        boxes: INFO_BOXES,
        ..Shot::of("info-cli-older-dark", "system/info", true)
    },
    Shot {
        size: vec2(1700.0, 1700.0),
        boxes: INFO_WIDE_BOXES,
        ..Shot::of("info-wide-dark", "system/info", true)
    },
    // The first-run setup, opened from the palette at five seconds and walked
    // step by step: the hardware dark, light, in English and where the
    // service takes no fan over; the measuring before, while and after the
    // rear case fan is measured, "Lüfter kalibrieren" pressed at six seconds;
    // the presets with the two waiting ports skipped; the summary.
    // The notice before the setup's first step, as an account sees it that
    // has not read it (ADR-0286).
    Shot {
        seconds: 6,
        setup: Some(Pictured::Notice),
        ..Shot::of("setup-notice-dark", "overview", true)
    },
    Shot {
        seconds: 6,
        setup: Some(Pictured::Notice),
        ..Shot::of("setup-notice-light", "overview", false)
    },
    Shot {
        seconds: 6,
        setup: Some(Pictured::Notice),
        language: Some("en"),
        ..Shot::of("setup-notice-english-dark", "overview", true)
    },
    Shot {
        seconds: 6,
        size: vec2(1240.0, 1000.0),
        setup: Some(Pictured::Hardware),
        ..Shot::of("setup-hardware-dark", "overview", true)
    },
    Shot {
        seconds: 6,
        size: vec2(1240.0, 1000.0),
        setup: Some(Pictured::Hardware),
        ..Shot::of("setup-hardware-light", "overview", false)
    },
    Shot {
        seconds: 6,
        size: vec2(1240.0, 1000.0),
        language: Some("en"),
        setup: Some(Pictured::Hardware),
        ..Shot::of("setup-hardware-english-dark", "overview", true)
    },
    Shot {
        seconds: 6,
        size: vec2(1240.0, 1000.0),
        address: Address {
            scenario: Scenario::Unarmed,
            ..Address::PLAIN
        },
        setup: Some(Pictured::Hardware),
        ..Shot::of("setup-hardware-unarmed-dark", "overview", true)
    },
    Shot {
        seconds: 6,
        size: vec2(1240.0, 1000.0),
        address: UNSECURED,
        setup: Some(Pictured::Hardware),
        ..Shot::of("setup-hardware-unsecured-dark", "overview", true)
    },
    Shot {
        seconds: 6,
        size: vec2(1240.0, 1300.0),
        setup: Some(Pictured::Calibrate),
        ..Shot::of("setup-calibrate-dark", "overview", true)
    },
    Shot {
        seconds: 10,
        after_ms: 600,
        size: vec2(1240.0, 1500.0),
        steps: &[crate::mock::Step::Calibrate(MEASURED_FIRST, 6000)],
        setup: Some(Pictured::Measuring),
        ..Shot::of("setup-measuring-dark", "overview", true)
    },
    Shot {
        seconds: 30,
        size: vec2(1240.0, 1500.0),
        steps: &[crate::mock::Step::Calibrate(MEASURED_FIRST, 6000)],
        setup: Some(Pictured::Measured),
        ..Shot::of("setup-measured-dark", "overview", true)
    },
    Shot {
        seconds: 6,
        size: vec2(1240.0, 1300.0),
        setup: Some(Pictured::Preset),
        ..Shot::of("setup-preset-dark", "overview", true)
    },
    Shot {
        seconds: 6,
        size: vec2(1240.0, 1000.0),
        setup: Some(Pictured::Done),
        ..Shot::of("setup-done-dark", "overview", true)
    },
    // "Alles ans BIOS" pressed on the overview's band at five seconds and
    // answered 300 ms later, with no question before it (ADR-0244): every
    // output with the BIOS, the band offering the way back, and the receipt
    // at the lower right with "Regelung wieder aufnehmen" on it - dark,
    // light and in English.
    Shot {
        after_ms: 600,
        steps: RELEASED,
        released: true,
        boxes: RELEASED_BOXES,
        ..Shot::of("released-dark", "overview", true)
    },
    Shot {
        after_ms: 600,
        steps: RELEASED,
        released: true,
        boxes: RELEASED_BOXES,
        ..Shot::of("released-light", "overview", false)
    },
    Shot {
        after_ms: 600,
        steps: RELEASED,
        released: true,
        language: Some("en"),
        boxes: RELEASED_BOXES_EN,
        ..Shot::of("released-dark-en", "overview", true)
    },
    // The dialogs of the frame: the question before the service is stopped,
    // raised from its page, dark, light and in English, before a restart,
    // and after a stop the made-up Windows refused; the question when a
    // program asks to deliver sensors, as it comes; and an info mark's sheet
    // open on the events page and under the overview's hour.
    Shot {
        dialog: Some(DialogShot::Service(crate::stopping::Question::Stop)),
        boxes: STOP_BOXES,
        ..Shot::of("stop-dark", "system/service", true)
    },
    Shot {
        dialog: Some(DialogShot::Service(crate::stopping::Question::Stop)),
        boxes: STOP_BOXES,
        ..Shot::of("stop-light", "system/service", false)
    },
    Shot {
        dialog: Some(DialogShot::Service(crate::stopping::Question::Stop)),
        language: Some("en"),
        boxes: STOP_BOXES_EN,
        ..Shot::of("stop-dark-en", "system/service", true)
    },
    Shot {
        dialog: Some(DialogShot::Service(crate::stopping::Question::Restart)),
        boxes: RESTART_BOXES,
        ..Shot::of("restart-dark", "system/service", true)
    },
    Shot {
        after_ms: 1500,
        dialog: Some(DialogShot::Refused(
            crate::stopping::Question::Stop,
            FailureCode::ElevatedFailed,
        )),
        address: Address {
            stop: crate::mock::address::StopWord::Failed,
            ..Address::PLAIN
        },
        boxes: STOP_FAILED_BOXES,
        ..Shot::of("stop-failed-dark", "system/service", true)
    },
    Shot {
        seconds: 6,
        address: Address {
            external: crate::mock::address::ExternalWord::Asks,
            ..Address::PLAIN
        },
        boxes: PROGRAM_BOXES,
        ..Shot::of("program-dark", "overview", true)
    },
    Shot {
        sheet: Some(|words| words.events_count_why()),
        boxes: EVENTS_SHEET_BOXES,
        ..Shot::of("events-sheet-dark", "events", true)
    },
    Shot {
        charts: true,
        sheet: Some(|words| words.why_four()),
        boxes: CHARTS_SHEET_BOXES,
        ..Shot::of("charts-sheet-dark", "overview", true)
    },
    // The bench's dialogs, of the rear case fan with its row opened on the
    // outputs' page: the calibration's as it opens, dark, light and in
    // English; its start pressed 50 ms later and the run five and a half
    // seconds in; the run done, and its table of points opened. The proof's
    // under `--mock-writing=unproven` the same three ways as it opens; its
    // start pressed and the parts four and a half seconds in; the run passed,
    // and failed under `--mock-proof=fails`.
    Shot {
        dialog: Some(DialogShot::Calibration(BENCH_OUTPUT, BenchShot::Form)),
        boxes: CALIBRATE_BOXES,
        ..Shot::of("calibrate-dark", BENCH_PAGE, true)
    },
    Shot {
        dialog: Some(DialogShot::Calibration(BENCH_OUTPUT, BenchShot::Form)),
        boxes: CALIBRATE_BOXES,
        ..Shot::of("calibrate-light", BENCH_PAGE, false)
    },
    Shot {
        language: Some("en"),
        dialog: Some(DialogShot::Calibration(BENCH_OUTPUT, BenchShot::Form)),
        boxes: CALIBRATE_BOXES_EN,
        ..Shot::of("calibrate-dark-en", BENCH_PAGE, true)
    },
    Shot {
        seconds: 10,
        after_ms: 600,
        steps: &[crate::mock::Step::Calibrate(BENCH_OUTPUT, 5050)],
        dialog: Some(DialogShot::Calibration(BENCH_OUTPUT, BenchShot::Run)),
        boxes: CALIBRATE_RUNNING_BOXES,
        ..Shot::of("calibrate-running-dark", BENCH_PAGE, true)
    },
    Shot {
        seconds: 30,
        steps: &[crate::mock::Step::Calibrate(BENCH_OUTPUT, 5050)],
        dialog: Some(DialogShot::Calibration(BENCH_OUTPUT, BenchShot::Run)),
        boxes: CALIBRATE_DONE_BOXES,
        ..Shot::of("calibrate-done-dark", BENCH_PAGE, true)
    },
    Shot {
        seconds: 30,
        size: vec2(1240.0, 1100.0),
        steps: &[crate::mock::Step::Calibrate(BENCH_OUTPUT, 5050)],
        dialog: Some(DialogShot::Calibration(BENCH_OUTPUT, BenchShot::Table)),
        boxes: CALIBRATE_TABLE_BOXES,
        ..Shot::of("calibrate-table-dark", BENCH_PAGE, true)
    },
    Shot {
        address: UNPROVEN,
        dialog: Some(DialogShot::Proof(BENCH_OUTPUT, BenchShot::Form)),
        boxes: PROOF_BOXES,
        ..Shot::of("proof-dark", BENCH_PAGE, true)
    },
    Shot {
        address: UNPROVEN,
        dialog: Some(DialogShot::Proof(BENCH_OUTPUT, BenchShot::Form)),
        boxes: PROOF_BOXES,
        ..Shot::of("proof-light", BENCH_PAGE, false)
    },
    Shot {
        address: UNPROVEN,
        language: Some("en"),
        dialog: Some(DialogShot::Proof(BENCH_OUTPUT, BenchShot::Form)),
        boxes: PROOF_BOXES,
        ..Shot::of("proof-dark-en", BENCH_PAGE, true)
    },
    Shot {
        seconds: 9,
        after_ms: 600,
        address: UNPROVEN,
        steps: &[crate::mock::Step::Prove(BENCH_OUTPUT, 5050)],
        dialog: Some(DialogShot::Proof(BENCH_OUTPUT, BenchShot::Run)),
        boxes: PROOF_RUNNING_BOXES,
        ..Shot::of("proof-running-dark", BENCH_PAGE, true)
    },
    Shot {
        seconds: 17,
        address: UNPROVEN,
        steps: &[crate::mock::Step::Prove(BENCH_OUTPUT, 5050)],
        dialog: Some(DialogShot::Proof(BENCH_OUTPUT, BenchShot::Run)),
        boxes: PROOF_PASSED_BOXES,
        ..Shot::of("proof-passed-dark", BENCH_PAGE, true)
    },
    Shot {
        seconds: 13,
        address: Address {
            proof: crate::mock::address::ProofWord::Fails,
            ..UNPROVEN
        },
        steps: &[crate::mock::Step::Prove(BENCH_OUTPUT, 5050)],
        dialog: Some(DialogShot::Proof(BENCH_OUTPUT, BenchShot::Run)),
        boxes: PROOF_FAILED_BOXES,
        ..Shot::of("proof-failed-dark", BENCH_PAGE, true)
    },
    // The saved copies and the import, opened by their rows on the settings
    // page: the list of copies under `--mock-rights=manage`, dark, light and
    // in English, and the question after the first of them was put back; the
    // import's summary once the made-up file has come, the same three ways,
    // the question after it was imported, and the refusal of a service that
    // went away under `--mock-scenario=offline` - opened at three seconds,
    // the service gone at four, "Importieren" pressed at five.
    Shot {
        address: MANAGE,
        dialog: Some(DialogShot::Backups),
        boxes: BACKUPS_BOXES,
        ..Shot::of("backups-dark", "settings", true)
    },
    Shot {
        address: MANAGE,
        dialog: Some(DialogShot::Backups),
        boxes: BACKUPS_BOXES,
        ..Shot::of("backups-light", "settings", false)
    },
    Shot {
        address: MANAGE,
        language: Some("en"),
        dialog: Some(DialogShot::Backups),
        boxes: BACKUPS_BOXES,
        ..Shot::of("backups-dark-en", "settings", true)
    },
    Shot {
        after_ms: 400,
        address: MANAGE,
        dialog: Some(DialogShot::BackupsKept),
        boxes: KEPT_BOXES,
        ..Shot::of("backups-kept-dark", "settings", true)
    },
    Shot {
        after_ms: 400,
        dialog: Some(DialogShot::Import(5, None)),
        boxes: IMPORT_BOXES,
        ..Shot::of("import-dark", "settings", true)
    },
    Shot {
        after_ms: 400,
        dialog: Some(DialogShot::Import(5, None)),
        boxes: IMPORT_BOXES,
        ..Shot::of("import-light", "settings", false)
    },
    Shot {
        after_ms: 400,
        language: Some("en"),
        dialog: Some(DialogShot::Import(5, None)),
        boxes: IMPORT_BOXES,
        ..Shot::of("import-dark-en", "settings", true)
    },
    Shot {
        after_ms: 600,
        dialog: Some(DialogShot::ImportKept),
        boxes: KEPT_BOXES,
        ..Shot::of("import-kept-dark", "settings", true)
    },
    Shot {
        after_ms: 400,
        address: Address {
            scenario: Scenario::Offline,
            ..Address::PLAIN
        },
        dialog: Some(DialogShot::Import(3, Some(FailureCode::Unreachable))),
        boxes: IMPORT_REFUSED_BOXES,
        ..Shot::of("import-refused-dark", "settings", true)
    },
    // The export's receipt with "Ordner öffnen": "Exportieren …" pressed at
    // five seconds, the receipt 600 ms later. Its box as measured: 856,
    // 627.63, 360 by 108.38, the button from 701, 24 high.
    Shot {
        after_ms: 600,
        exported: true,
        boxes: EXPORTED_BOXES,
        ..Shot::of("exported-dark", "settings", true)
    },
    Shot {
        after_ms: 600,
        exported: true,
        boxes: EXPORTED_BOXES,
        ..Shot::of("exported-light", "settings", false)
    },
    Shot {
        after_ms: 600,
        language: Some("en"),
        exported: true,
        boxes: EXPORTED_BOXES,
        ..Shot::of("exported-dark-en", "settings", true)
    },
    // The driver's button beside its warning: the overview under
    // `--mock-driver=outdated`, its row measured at 426, 333.33, 500.95 by
    // 60.2; a press under `--mock-driver=missing` and `--mock-install=failed`
    // at five seconds, its refusal under the button two seconds later, the
    // row 145.08 high; and step 1 of the setup, the line 619.5, 247.47, 582
    // by 168.94.
    Shot {
        address: Address {
            driver: DriverWord::Outdated,
            ..Address::PLAIN
        },
        boxes: &[("driver row", [426, 333, 927, 394])],
        ..Shot::of("driver-dark", "overview", true)
    },
    Shot {
        address: Address {
            driver: DriverWord::Outdated,
            ..Address::PLAIN
        },
        boxes: &[("driver row", [426, 333, 927, 394])],
        ..Shot::of("driver-light", "overview", false)
    },
    Shot {
        address: Address {
            driver: DriverWord::Outdated,
            ..Address::PLAIN
        },
        language: Some("en"),
        ..Shot::of("driver-english-dark", "overview", true)
    },
    Shot {
        after_ms: 2000,
        address: Address {
            driver: DriverWord::Missing,
            ..Address::PLAIN
        },
        installed: Some(crate::installing::Outcome::Refused(
            FailureCode::ElevatedFailed,
        )),
        boxes: &[("driver row", [426, 333, 927, 479])],
        ..Shot::of("driver-failed-dark", "overview", true)
    },
    Shot {
        seconds: 6,
        size: vec2(1240.0, 1000.0),
        address: Address {
            driver: DriverWord::Outdated,
            ..Address::PLAIN
        },
        setup: Some(Pictured::Hardware),
        boxes: &[("driver line", [619, 247, 1202, 417])],
        ..Shot::of("setup-hardware-driver-dark", "overview", true)
    },
    // The band over a configuration that could not be read:
    // `--mock-config=sealed`, the band measured at the column's top, 977 by
    // 136.58; without the right "Verwalten" its button switched off with
    // the mark beside it, with it the button alone.
    Shot {
        address: Address {
            config: ConfigWord::Sealed,
            ..Address::PLAIN
        },
        boxes: &[("band", [232, 68, 1209, 205])],
        ..Shot::of("sealed-dark", "overview", true)
    },
    Shot {
        address: Address {
            config: ConfigWord::Sealed,
            ..Address::PLAIN
        },
        boxes: &[("band", [232, 68, 1209, 205])],
        ..Shot::of("sealed-light", "overview", false)
    },
    Shot {
        address: Address {
            config: ConfigWord::Sealed,
            ..Address::PLAIN
        },
        language: Some("en"),
        ..Shot::of("sealed-english-dark", "overview", true)
    },
    Shot {
        address: Address {
            config: ConfigWord::Sealed,
            rights: RightsWord::Manage,
            ..Address::PLAIN
        },
        boxes: &[("band", [232, 68, 1209, 205])],
        ..Shot::of("sealed-manage-dark", "overview", true)
    },
    // The list under the header's light, pressed at five seconds: under
    // `--mock-scenario=emergency` its alarm, nobody having acknowledged it,
    // and under `--mock-driver=outdated` no alarm and the driver's warning
    // with its button.
    Shot {
        address: EMERGENCY,
        messages: true,
        boxes: MESSAGES_BOXES,
        ..Shot::of("messages-dark", "overview", true)
    },
    Shot {
        address: EMERGENCY,
        messages: true,
        boxes: MESSAGES_BOXES,
        ..Shot::of("messages-light", "overview", false)
    },
    Shot {
        address: EMERGENCY,
        messages: true,
        language: Some("en"),
        boxes: MESSAGES_BOXES,
        ..Shot::of("messages-english-dark", "overview", true)
    },
    Shot {
        address: Address {
            driver: DriverWord::Outdated,
            ..Address::PLAIN
        },
        messages: true,
        boxes: &[("sheet", [544, 44, 944, 305])],
        ..Shot::of("messages-driver-dark", "overview", true)
    },
    Shot {
        address: Address {
            driver: DriverWord::Outdated,
            ..Address::PLAIN
        },
        messages: true,
        language: Some("en"),
        boxes: &[("sheet", [544, 44, 944, 305])],
        ..Shot::of("messages-driver-english-light", "overview", false)
    },
    // The other bands over every page: the emergency rule without a reading
    // (`--mock-rule=lost`), the bus held (`--mock-bus=held`), and the
    // readings overdue, the frame of the first second the last
    // (`--mock-frames=stop`), the page under it dimmed.
    Shot {
        address: LOST,
        boxes: STACKED_BAND,
        ..Shot::of("lost-dark", "overview", true)
    },
    Shot {
        address: LOST,
        boxes: STACKED_BAND,
        ..Shot::of("lost-light", "overview", false)
    },
    Shot {
        address: LOST,
        language: Some("en"),
        ..Shot::of("lost-english-dark", "overview", true)
    },
    Shot {
        address: HELD,
        boxes: STACKED_BAND,
        ..Shot::of("busy-dark", "overview", true)
    },
    Shot {
        address: HELD,
        boxes: STACKED_BAND,
        ..Shot::of("busy-light", "overview", false)
    },
    Shot {
        address: HELD,
        language: Some("en"),
        ..Shot::of("busy-english-dark", "overview", true)
    },
    // The bus held while the outputs are taken over (`--mock-bus=stuck`): at
    // twelve seconds the alarm `bus_held` stands, raised at nine, and the list
    // under the light holds it (ADR-0220).
    Shot {
        address: STUCK,
        seconds: 12,
        ..Shot::of("bus-stuck-dark", "overview", true)
    },
    Shot {
        address: STUCK,
        seconds: 12,
        ..Shot::of("bus-stuck-light", "overview", false)
    },
    Shot {
        address: STUCK,
        seconds: 12,
        messages: true,
        ..Shot::of("bus-stuck-messages-dark", "overview", true)
    },
    Shot {
        address: STUCK,
        seconds: 12,
        messages: true,
        language: Some("en"),
        ..Shot::of("bus-stuck-messages-english-dark", "overview", true)
    },
    // A data directory that is not the service's own
    // (`--mock-scenario=unsecured`, ADR-0221): the run reads only, the band
    // and the list under the light say why.
    Shot {
        address: UNSECURED,
        ..Shot::of("unsecured-dark", "overview", true)
    },
    Shot {
        address: UNSECURED,
        ..Shot::of("unsecured-light", "overview", false)
    },
    Shot {
        address: UNSECURED,
        messages: true,
        ..Shot::of("unsecured-messages-dark", "overview", true)
    },
    Shot {
        address: UNSECURED,
        language: Some("en"),
        ..Shot::of("unsecured-english-dark", "overview", true)
    },
    Shot {
        address: STOPPED,
        boxes: OVERDUE_BAND,
        ..Shot::of("overdue-dark", "overview", true)
    },
    Shot {
        address: STOPPED,
        boxes: OVERDUE_BAND,
        ..Shot::of("overdue-light", "overview", false)
    },
    Shot {
        address: STOPPED,
        language: Some("en"),
        ..Shot::of("overdue-english-dark", "overview", true)
    },
    // Step 5.5: the question on closing the window with a curve draft unsaved,
    // dark, light and in English.
    Shot {
        nudged: true,
        closed: true,
        boxes: CLOSE_BOXES,
        ..Shot::of("close-question-dark", "rules/profiles-and-curves", true)
    },
    Shot {
        nudged: true,
        closed: true,
        boxes: CLOSE_BOXES,
        ..Shot::of("close-question-light", "rules/profiles-and-curves", false)
    },
    Shot {
        nudged: true,
        closed: true,
        language: Some("en"),
        boxes: CLOSE_BOXES,
        ..Shot::of(
            "close-question-english-dark",
            "rules/profiles-and-curves",
            true,
        )
    },
    // The same question when the program is ended over the draft, in the
    // words of ending (decided on 2026-11-14).
    Shot {
        nudged: true,
        quitting: true,
        boxes: CLOSE_BOXES,
        ..Shot::of("quit-question-dark", "rules/profiles-and-curves", true)
    },
    // The sheet that picks the temperatures' lines (ADR-0093).
    Shot {
        charts: true,
        lines: Some("temperature"),
        boxes: LINES_BOXES,
        ..Shot::of("charts-lines-dark", "overview", true)
    },
    Shot {
        charts: true,
        lines: Some("temperature"),
        boxes: LINES_BOXES,
        ..Shot::of("charts-lines-light", "overview", false)
    },
    Shot {
        charts: true,
        lines: Some("temperature"),
        language: Some("en"),
        boxes: LINES_BOXES,
        ..Shot::of("charts-lines-english-dark", "overview", true)
    },
    // The tip of the curve's name field, under it (`side="bottom"`).
    Shot {
        hover: Some(Pos2::new(530.0, 133.0)),
        boxes: TIP_BOXES,
        ..Shot::of("curves-tip-dark", "rules/profiles-and-curves", true)
    },
    Shot {
        hover: Some(Pos2::new(530.0, 133.0)),
        boxes: TIP_BOXES,
        ..Shot::of("curves-tip-light", "rules/profiles-and-curves", false)
    },
    Shot {
        hover: Some(Pos2::new(530.0, 133.0)),
        language: Some("en"),
        boxes: TIP_BOXES,
        ..Shot::of("curves-tip-english-dark", "rules/profiles-and-curves", true)
    },
    // Step 5.6: what scrolls in its own box, wraps or gives way in a short
    // or narrow window - the header without the brand under 411 px, the
    // side bar's entries cut over its foot, the light's list, the saved
    // copies and the import with their bodies giving way, and the drives',
    // the events', the curve editor's, the network's and the setup's pages
    // where they wrap or scroll sideways.
    Shot {
        size: vec2(323.0, 600.0),
        ..Shot::of("narrow-header-dark", "overview", true)
    },
    Shot {
        size: vec2(1240.0, 400.0),
        ..Shot::of("short-side-dark", "overview", true)
    },
    Shot {
        size: vec2(1240.0, 400.0),
        address: EMERGENCY,
        messages: true,
        ..Shot::of("messages-short-dark", "overview", true)
    },
    Shot {
        size: vec2(1240.0, 330.0),
        address: MANAGE,
        dialog: Some(DialogShot::Backups),
        ..Shot::of("backups-short-dark", "settings", true)
    },
    Shot {
        size: vec2(1240.0, 400.0),
        after_ms: 400,
        dialog: Some(DialogShot::Import(5, None)),
        ..Shot::of("import-short-dark", "settings", true)
    },
    Shot {
        size: vec2(560.0, 1400.0),
        ..Shot::of("drives-narrow-dark", "hardware/drives", true)
    },
    Shot {
        size: vec2(560.0, 760.0),
        ..Shot::of("events-narrow-dark", "events", true)
    },
    Shot {
        size: vec2(560.0, 760.0),
        ..Shot::of("curves-narrow-dark", "rules/profiles-and-curves", true)
    },
    Shot {
        size: vec2(560.0, 1000.0),
        ..Shot::of("network-narrow-dark", "hardware/network", true)
    },
    Shot {
        seconds: 6,
        size: vec2(760.0, 1300.0),
        setup: Some(Pictured::Calibrate),
        ..Shot::of("setup-calibrate-narrow-dark", "overview", true)
    },
    // More of the made-up service's switches: the scenario `limited` - its
    // band and alarms on the overview, the light's list of them, the output
    // another program took on the page "Ausgänge", the drive that answers
    // nothing; the board the table has a row for; and the other machines of
    // `--mock-machine=` - the unmatched card, two and three adapters, no
    // board chip, at the sizes measured for them.
    Shot {
        address: LIMITED,
        ..Shot::of("overview-limited-dark", "overview", true)
    },
    // The outputs in trouble on the overview's band (ADR-0241): the rear
    // case fan given up on with its high alarm, and every output the rule
    // would take over with its board for want of the rule's reading, the
    // loop's sentence over them.
    Shot {
        address: Address {
            scenario: Scenario::Undriveable,
            ..Address::PLAIN
        },
        ..Shot::of("overview-undriveable-dark", "overview", true)
    },
    Shot {
        address: Address {
            scenario: Scenario::SourceLost,
            ..Address::PLAIN
        },
        ..Shot::of("overview-source-lost-dark", "overview", true)
    },
    Shot {
        address: LIMITED,
        messages: true,
        ..Shot::of("messages-limited-dark", "overview", true)
    },
    Shot {
        address: LIMITED,
        ..Shot::of("outputs-limited-dark", "rules/outputs", true)
    },
    Shot {
        size: vec2(1240.0, 1900.0),
        address: LIMITED,
        ..Shot::of("drives-limited-dark", "hardware/drives", true)
    },
    Shot {
        address: Address {
            board: BoardWord::Table,
            ..Address::PLAIN
        },
        ..Shot::of("overview-table-dark", "overview", true)
    },
    Shot {
        address: Address {
            machine: MachineWord::Unmatched,
            ..Address::PLAIN
        },
        ..Shot::of("graphics-unmatched-dark", "hardware/gpu/0", true)
    },
    Shot {
        size: vec2(1443.0, 900.0),
        address: Address {
            machine: MachineWord::TwoAdapters,
            ..Address::PLAIN
        },
        ..Shot::of("overview-two-adapters-dark", "overview", true)
    },
    Shot {
        size: vec2(1600.0, 900.0),
        address: Address {
            machine: MachineWord::ThreeAdapters,
            ..Address::PLAIN
        },
        ..Shot::of("overview-three-adapters-dark", "overview", true)
    },
    Shot {
        size: vec2(1443.0, 900.0),
        address: Address {
            machine: MachineWord::Boardless,
            ..Address::PLAIN
        },
        ..Shot::of("overview-boardless-dark", "overview", true)
    },
];

/// The scenario `limited` (`--mock-scenario=limited`).
const LIMITED: Address = Address {
    scenario: Scenario::Limited,
    ..Address::PLAIN
};

/// The question on closing, 420 wide in the middle of the window; the sheet
/// of lines from the count's end, 300 wide and cut by the hour's foot - in
/// the hour cut out ([`compared_part`]), its edge from 148 to 447 and from
/// 32 down, measured in its three pictures on 2026-12-05 -; the name field's
/// tip under the field - as measured.
const CLOSE_BOXES: &[(&str, [u32; 4])] = &[("dialog", [410, 304, 830, 456])];
const LINES_BOXES: &[(&str, [u32; 4])] = &[("sheet", [148, 32, 448, 264])];
const TIP_BOXES: &[(&str, [u32; 4])] = &[("tip", [446, 156, 737, 186])];

/// The list under the light, as measured: from 544, 44 under the light, 400
/// wide, its end on the light's; 186 high with the emergency's alarm, 261
/// with the driver's warning and its button.
const MESSAGES_BOXES: &[(&str, [u32; 4])] = &[("sheet", [544, 44, 944, 230])];

/// A stacked band at the column's top, 977 by 81 - the name and two lines
/// of the sentence -, and the band of readings overdue, 977 by 39.
const STACKED_BAND: &[(&str, [u32; 4])] = &[("band", [232, 68, 1209, 149])];
const OVERDUE_BAND: &[(&str, [u32; 4])] = &[("band", [232, 68, 1209, 107])];

/// The made-up machine in its emergency (`--mock-scenario=emergency`).
const EMERGENCY: Address = Address {
    scenario: Scenario::Emergency,
    ..Address::PLAIN
};

/// The made-up rule without a reading (`--mock-rule=lost`).
const LOST: Address = Address {
    rule: crate::mock::address::RuleWord::Lost,
    ..Address::PLAIN
};

/// The made-up board's bus held by another program (`--mock-bus=held`).
const HELD: Address = Address {
    bus: crate::mock::address::BusWord::Held,
    ..Address::PLAIN
};

/// The made-up board's bus held while its outputs are taken over
/// (`--mock-bus=stuck`).
const STUCK: Address = Address {
    bus: crate::mock::address::BusWord::Stuck,
    ..Address::PLAIN
};

/// The made-up data directory that is not the service's own
/// (`--mock-scenario=unsecured`).
const UNSECURED: Address = Address {
    scenario: Scenario::Unsecured,
    ..Address::PLAIN
};

/// The made-up frames stopped after the first second (`--mock-frames=stop`).
const STOPPED: Address = Address {
    frames: crate::mock::address::FramesWord::Stop,
    ..Address::PLAIN
};
/// The export's receipt at the lower right.
const EXPORTED_BOXES: &[(&str, [u32; 4])] = &[("toast", [856, 627, 1216, 736])];

/// Every output handed to the BIOS before the picture, as "Alles ans BIOS"
/// hands them over (ADR-0244).
const RELEASED: &[crate::mock::Step] = &[crate::mock::Step::Release];

/// The receipt of "Alles ans BIOS" at the lower right, measured in the mock
/// on 2026-11-13: 856, 609.5, 360 by 126.5 in either language, its button
/// from 701, 24 high.
const RELEASED_BOXES: &[(&str, [u32; 4])] = &[("toast", [856, 609, 1216, 736])];
const RELEASED_BOXES_EN: &[(&str, [u32; 4])] = RELEASED_BOXES;

/// The made-up session with the right "Verwalten" (`--mock-rights=manage`).
const MANAGE: Address = Address {
    rights: RightsWord::Manage,
    ..Address::PLAIN
};

/// The saved copies and the import, measured at 1240 by 760 on
/// 2026-11-02: the list from 360, 181.94, 520 by 396.13, in either
/// language; the import's summary from 193.22, 373.56 high, in either
/// language, with the refusal from 135.63, 488.75 high; the question after
/// either from 410, 273.95, 420 by 212.08.
const BACKUPS_BOXES: &[(&str, [u32; 4])] = &[("dialog", [360, 181, 880, 578])];
const IMPORT_BOXES: &[(&str, [u32; 4])] = &[("dialog", [360, 193, 880, 567])];
const IMPORT_REFUSED_BOXES: &[(&str, [u32; 4])] = &[("dialog", [360, 135, 880, 624])];
const KEPT_BOXES: &[(&str, [u32; 4])] = &[("dialog", [410, 273, 830, 486])];

/// The curve editor's page, and the menus its pictures show.
const CURVES: &str = "rules/profiles-and-curves";
const CURVES_TAB_MENU: crate::pages::curve_editor::Pictured =
    crate::pages::curve_editor::Pictured::Menu(crate::pages::curve_editor::PicturedMenu::Tab);
const CURVES_ADD_MENU: crate::pages::curve_editor::Pictured =
    crate::pages::curve_editor::Pictured::Menu(crate::pages::curve_editor::PicturedMenu::Add);
const CURVES_ROW_MENU: crate::pages::curve_editor::Pictured =
    crate::pages::curve_editor::Pictured::Menu(crate::pages::curve_editor::PicturedMenu::Row);

/// The curve editor's menus and dialogues, measured at 1240 by 760 on
/// 2026-11-02: the tab's menu from 294, 100, 280 by 160.91 - from 298
/// in English, the tab being wider -; "+"'s from 323, 139, 300 by 520, cut
/// there, and the first card's from 116, 184, 125.56 high (both measured
/// again on 2026-11-21, ADR-0275); "Neues Profil" from 400,
/// 257.74, 440 by 244.52; the copy into another profile from 283.06,
/// 193.88 high, from another one from 256.09, 247.81 high; the question
/// before a curve goes from 410, 304.41, 420 by 151.19, before a profile
/// goes from 294.25, 171.48 high - in either language.
const TAB_MENU_BOXES: &[(&str, [u32; 4])] = &[("menu", [294, 100, 574, 261])];
const TAB_MENU_BOXES_EN: &[(&str, [u32; 4])] = &[("menu", [298, 100, 578, 261])];
const ADD_MENU_BOXES: &[(&str, [u32; 4])] = &[("menu", [323, 139, 623, 659])];
const ROW_MENU_BOXES: &[(&str, [u32; 4])] = &[("menu", [116, 184, 416, 310])];
const PROFILE_NEW_BOXES: &[(&str, [u32; 4])] = &[("dialog", [400, 257, 840, 503])];
const COPY_TO_BOXES: &[(&str, [u32; 4])] = &[("dialog", [400, 283, 840, 477])];
const DELETE_CURVE_BOXES: &[(&str, [u32; 4])] = &[("dialog", [410, 304, 830, 456])];

/// The empty profile, measured at 1240 by 760 on 2026-11-21 once its
/// start page stood in the editor's place (ADR-0275): the tabs as the
/// page's other shots have them; the offers' edges from 635, 292 to 1209,
/// 572, three to a row; "Hier regelbar" under them from 584 down to the
/// status bar; the custom sensors' cards on the left from 232, 309 to 623,
/// 373.
const EMPTY_BOXES: &[(&str, [u32; 4])] = &[
    ("tabs", [232, 68, 1209, 99]),
    ("offers", [635, 292, 1209, 572]),
    ("outputs", [635, 584, 1209, 730]),
    ("custom sensors", [232, 309, 623, 373]),
];

/// The made-up board's chip written before it is proven
/// (`--mock-writing=unproven`).
const UNPROVEN: Address = Address {
    writing: crate::mock::address::WritingWord::Unproven,
    ..Address::PLAIN
};

/// The dialogs' frames, measured at 1240 by 760 on 2026-11-01: the stop's
/// from 227.52, 480 by 304.97, in either language; the restart's from
/// 242.66, 274.67 high; the refused stop's from 192.07, 375.86 high; the
/// program's from 232.52, 294.97 high. The sheets likewise: on the events
/// page from 558, 272, 360 by 142.73. The sheet of the hour's count in the
/// hour cut out ([`compared_part`]), measured in its picture on 2026-12-05:
/// its edge from 115 to 474 and from 36 to 108.
const STOP_BOXES: &[(&str, [u32; 4])] = &[("dialog", [380, 227, 860, 533])];
const STOP_BOXES_EN: &[(&str, [u32; 4])] = STOP_BOXES;
const RESTART_BOXES: &[(&str, [u32; 4])] = &[("dialog", [380, 242, 860, 518])];
const STOP_FAILED_BOXES: &[(&str, [u32; 4])] = &[("dialog", [380, 192, 860, 568])];
const PROGRAM_BOXES: &[(&str, [u32; 4])] = &[("dialog", [380, 232, 860, 528])];
const EVENTS_SHEET_BOXES: &[(&str, [u32; 4])] = &[("sheet", [558, 272, 918, 415])];
const CHARTS_SHEET_BOXES: &[(&str, [u32; 4])] = &[("sheet", [115, 36, 475, 109])];

/// The bench's dialogs, measured on 2026-11-02: the calibration's form from
/// 165.02, 640 by 429.95, in English from 175.17, 409.66 high; while it runs
/// from 172.73, 414.52 high; done from 100.84, 558.30 high, and with its
/// table of points opened in a window 1100 high from 118.11, 863.77 high. The
/// proof's form from 218.59, 560 by 322.80, in either language; while it runs
/// from 227.47, 305.05 high; passed from 266.58, 226.83 high; failed from
/// 283.92, 192.16 high.
const CALIBRATE_BOXES: &[(&str, [u32; 4])] = &[("dialog", [300, 165, 940, 595])];
const CALIBRATE_BOXES_EN: &[(&str, [u32; 4])] = &[("dialog", [300, 175, 940, 585])];
const CALIBRATE_RUNNING_BOXES: &[(&str, [u32; 4])] = &[("dialog", [300, 172, 940, 588])];
const CALIBRATE_DONE_BOXES: &[(&str, [u32; 4])] = &[("dialog", [300, 100, 940, 660])];
const CALIBRATE_TABLE_BOXES: &[(&str, [u32; 4])] = &[("dialog", [300, 118, 940, 982])];
const PROOF_BOXES: &[(&str, [u32; 4])] = &[("dialog", [340, 218, 900, 542])];
const PROOF_RUNNING_BOXES: &[(&str, [u32; 4])] = &[("dialog", [340, 227, 900, 533])];
const PROOF_PASSED_BOXES: &[(&str, [u32; 4])] = &[("dialog", [340, 266, 900, 494])];
const PROOF_FAILED_BOXES: &[(&str, [u32; 4])] = &[("dialog", [340, 283, 900, 477])];

/// The info page as it opens at 1240 by 760, measured in the mock on
/// 2026-11-01: the band from 68.39, 115.17 high; the list from 195.56,
/// 366.77 high; the two cards from 574.33 down to the status bar.
const INFO_BOXES: &[(&str, [u32; 4])] = &[
    ("band", [232, 68, 1209, 184]),
    ("parts", [232, 195, 1209, 563]),
    ("pair", [232, 574, 1209, 730]),
];

/// The whole page at 1240 by 1900: the two cards 482.50 wide and 426.72
/// high, the Windows from 1013.05, 247.23 high, the licences from 1272.28,
/// 416.13 high.
const INFO_WHOLE_BOXES: &[(&str, [u32; 4])] = &[
    ("band", [232, 68, 1209, 184]),
    ("parts", [232, 195, 1209, 563]),
    ("link", [232, 574, 715, 1002]),
    ("places", [726, 574, 1209, 1002]),
    ("windows", [232, 1013, 1209, 1261]),
    ("licences", [232, 1272, 1209, 1689]),
];

/// Under a service older than the window: its Windows a sentence, 80.69
/// high, the licences from 1105.74.
const INFO_OLDER_BOXES: &[(&str, [u32; 4])] = &[
    ("band", [232, 68, 1209, 184]),
    ("parts", [232, 195, 1209, 563]),
    ("link", [232, 574, 715, 1002]),
    ("places", [726, 574, 1209, 1002]),
    ("windows", [232, 1013, 1209, 1094]),
    ("licences", [232, 1105, 1209, 1522]),
];

/// At 1700 by 1700: the band 101.08 high, the list from 181.47, the two
/// cards from 542.84, 712.50 wide and 409.33 high, the Windows from 964.17,
/// the licences from 1171.89.
const INFO_WIDE_BOXES: &[(&str, [u32; 4])] = &[
    ("band", [232, 68, 1669, 170]),
    ("parts", [232, 181, 1669, 531]),
    ("link", [232, 542, 945, 952]),
    ("places", [956, 542, 1669, 952]),
    ("windows", [232, 964, 1669, 1160]),
    ("licences", [232, 1171, 1669, 1539]),
];

/// A switch's card at 1240 by 1600 under the programs' card, which ends at
/// 1201.19 (`SETTINGS_WHOLE_BOXES`): from 1213.19, as tall as its card -
/// the embedded controller 244.33, the SMU table 296.50, the notebook's
/// fans 261.72, measured in the mock on 2026-10-31 - and cut at the
/// shortest; the notifications under it.
const SETTINGS_SWITCH_BOXES: &[(&str, [u32; 4])] = &[
    ("programs", [232, 1059, 1209, 1202]),
    ("switch", [232, 1213, 1209, 1457]),
];

/// The program allowed: the programs' card from 1059.72 with its entry.
const SETTINGS_PROGRAM_BOXES: &[(&str, [u32; 4])] = &[
    ("operators", [232, 825, 1209, 1048]),
    ("programs", [232, 1059, 1209, 1273]),
];

/// The embedded controller switched on with "Verwalten": the programs'
/// card from 1063.14, the switch's under it without a reason at its foot.
const SETTINGS_SWITCHED_BOXES: &[(&str, [u32; 4])] = &[
    ("programs", [232, 1063, 1209, 1205]),
    ("switch", [232, 1216, 1209, 1410]),
];

/// The report's card at the page's foot while the detailed report runs.
const SETTINGS_RUNNING_BOXES: &[(&str, [u32; 4])] = &[("report", [232, 147, 1209, 714])];

/// The detailed report's text in its dialog, 880 wide in the window's
/// middle.
const SETTINGS_SHOWN_BOXES: &[(&str, [u32; 4])] = &[("dialog", [180, 69, 1060, 691])];

/// The settings page as it opens at 1240 by 760, measured in the mock on
/// 2026-10-31: the title and its sentence from 68.39 to 136.23, the window's
/// card from 148.23, 408.52 high, the rule's from 568.75.
const SETTINGS_BOXES: &[(&str, [u32; 4])] = &[
    ("title", [232, 68, 1209, 137]),
    ("window", [232, 148, 1209, 557]),
    ("rule", [232, 568, 1209, 730]),
];

/// The whole page at 1240 by 2400, one column of 977: the rule's card
/// 244.33 high, the approved accounts from 825.08, the programs' from
/// 1059.72, the notifications from 1213.19, the line from 1416.25, the
/// backup from 1452.25 and the report from 1788.17 to 2305.33.
const SETTINGS_WHOLE_BOXES: &[(&str, [u32; 4])] = &[
    ("window", [232, 148, 1209, 557]),
    ("rule", [232, 568, 1209, 813]),
    ("operators", [232, 825, 1209, 1048]),
    ("programs", [232, 1059, 1209, 1202]),
    ("notices", [232, 1213, 1209, 1405]),
    ("moved", [232, 1416, 1209, 1441]),
    ("backup", [232, 1452, 1209, 1777]),
    ("report", [232, 1788, 1209, 2306]),
];

/// With the right "Verwalten" at 1240 by 1500: the rule's card 241.84 high
/// without a reason at its foot, the approved accounts from 822.59 with
/// their field, 228.55 high.
const SETTINGS_MANAGE_BOXES: &[(&str, [u32; 4])] = &[
    ("window", [232, 148, 1209, 557]),
    ("rule", [232, 568, 1209, 811]),
    ("operators", [232, 822, 1209, 1052]),
    ("programs", [232, 1063, 1209, 1205]),
    ("notices", [232, 1216, 1209, 1408]),
];

/// The same with "Eigene Werte" pressed: the rule's card 443.61 high with
/// its three fields, the approved accounts from 1024.36.
const SETTINGS_OWN_BOXES: &[(&str, [u32; 4])] = &[
    ("rule", [232, 568, 1209, 1013]),
    ("operators", [232, 1024, 1209, 1253]),
    ("programs", [232, 1264, 1209, 1407]),
];

/// At 1700 by 1500, two columns of 712.5 from 102.69: the window's card,
/// the rule's, the approved accounts and the programs' at the left; the
/// notifications, the line, the backup and the report at the right.
const SETTINGS_WIDE_BOXES: &[(&str, [u32; 4])] = &[
    ("title", [232, 68, 1669, 91]),
    ("window", [232, 102, 945, 581]),
    ("rule", [232, 592, 945, 890]),
    ("operators", [232, 901, 945, 1124]),
    ("programs", [232, 1135, 945, 1278]),
    ("notices", [956, 102, 1669, 349]),
    ("moved", [956, 360, 1669, 385]),
    ("backup", [956, 396, 1669, 756]),
    ("report", [956, 767, 1669, 1406]),
];

/// The log page as it opens at 1240 by 760, measured in the mock on
/// 2026-10-31: the card's head from 69.39 to 119.78, the bar from 129.78 to
/// 192.08, the list from 202.08, 354.06 high, the column under it from
/// 568.14 and the sentence under both from 683.61.
const LOGS_BOXES: &[(&str, [u32; 4])] = &[
    ("head", [233, 69, 1208, 120]),
    ("bar", [247, 129, 1194, 193]),
    ("list", [247, 202, 1194, 557]),
    ("column", [247, 568, 1194, 674]),
    ("sentence", [247, 683, 1194, 701]),
];

/// The same with the newest line picked: the list 229.77 high, the column
/// from 443.84.
const LOGS_HANDED_BOXES: &[(&str, [u32; 4])] = &[
    ("head", [233, 69, 1208, 120]),
    ("bar", [247, 129, 1194, 193]),
    ("list", [247, 202, 1194, 432]),
    ("column", [247, 443, 1194, 674]),
    ("sentence", [247, 683, 1194, 701]),
];

/// At 1440 by 900, the card 1177 wide: the bar in one row, the list from
/// 170.08, 795 wide and 643.53 high, the column of 340 beside it, the
/// sentence from 823.61 - measured in the mock on 2026-10-31.
const LOGS_WIDE_BOXES: &[(&str, [u32; 4])] = &[
    ("head", [233, 69, 1408, 120]),
    ("bar", [247, 129, 1394, 161]),
    ("list", [247, 170, 1042, 814]),
    ("column", [1054, 170, 1394, 814]),
    ("sentence", [247, 823, 1394, 841]),
];

/// The service's page as it opens at 1240 by 760, measured in the mock on
/// 2026-10-31: the band from 102.69, 70.59 high; the cards "Betrieb" and
/// "Regelung" from 185.28, 482.50 wide with 12 between them.
const SERVICE_BOXES: &[(&str, [u32; 4])] = &[
    ("band", [232, 102, 1209, 174]),
    ("operation", [232, 185, 715, 730]),
    ("regulation", [726, 185, 1209, 730]),
];

/// The same at 1240 by 1400, the whole page: the first row 479.27 high, the
/// second from 676.55 and 578.34 high, the sentence under them from
/// 1266.89.
const SERVICE_WHOLE_BOXES: &[(&str, [u32; 4])] = &[
    ("band", [232, 102, 1209, 174]),
    ("operation", [232, 185, 715, 665]),
    ("regulation", [726, 185, 1209, 665]),
    ("logging", [232, 676, 715, 1255]),
    ("recent", [726, 676, 1209, 1255]),
    ("elevation", [232, 1266, 1209, 1285]),
];

/// The page "Ausgänge" as it opens at 1240 by 760, measured in the mock on
/// 2026-10-31: the head and its sentence from 101.64 to 157.70, the picture
/// from 169.70 down to the status bar.
const CONTROL_BOXES: &[(&str, [u32; 4])] = &[
    ("head", [232, 101, 1209, 158]),
    ("flow head", [232, 169, 1209, 245]),
    ("lanes", [232, 245, 1209, 730]),
];

/// The window each kind's settings are drawn in, every section open, tall
/// enough for the longest: the graph with three fans and the limits of
/// each, to 2495.
const KIND_SIZE: Vec2 = vec2(1240.0, 2600.0);

/// The boxes of the curve editor's pictures as it opens, at 1240 by 760
/// (measured in the mock on 2026-11-21, ADR-0275): the cards 391 px wide
/// from 232, the editor beside them from 635 - its bar two lines, undo and
/// redo on the name's, since the decision of the same day (`curve_head.rs`),
/// and what is under it 37 px higher than with three.
const CURVE_BOXES: &[(&str, [u32; 4])] = &[
    ("tabs", [232, 68, 1209, 99]),
    ("cards", [232, 110, 623, 730]),
    ("head", [635, 110, 1209, 193]),
    ("findings", [635, 205, 1209, 284]),
    ("surface", [635, 296, 1209, 730]),
];

/// The wired card as the page opens, measured in the mock on 2026-10-31:
/// the head from 102.64 to 161.78, the two rates to 250.34, the bars and
/// the rows to 640.03.
const NETWORK_BOXES: &[(&str, [u32; 4])] = &[
    ("head", [233, 102, 1208, 162]),
    ("rates", [233, 162, 1208, 250]),
    ("rows", [233, 250, 1208, 640]),
];

/// The battery's card as the page opens, measured in the mock on
/// 2026-10-31: the head from 102.64 to 141.94, the readings to 275.80, the
/// rows to 414.13.
const BATTERY_BOXES: &[(&str, [u32; 4])] = &[
    ("head", [233, 102, 1208, 142]),
    ("readings", [233, 142, 1208, 276]),
    ("rows", [233, 276, 1208, 414]),
];

/// The NVMe drive's card as the page opens, measured in the mock on
/// 2026-10-31: the head from 102.64 to 161.52, the counters to 251, what
/// is now from 265 to 536.45.
const DRIVES_BOXES: &[(&str, [u32; 4])] = &[
    ("head", [233, 102, 1208, 162]),
    ("counters", [233, 162, 1208, 251]),
    ("now", [247, 265, 1194, 537]),
];

/// The memory card's head and its three numbers as the page opens,
/// measured in the mock on 2026-10-31: the head from 102.64 to 141.94, the
/// numbers to 400.50.
const MEMORY_BOXES: &[(&str, [u32; 4])] = &[
    ("head", [233, 102, 1208, 142]),
    ("readings", [233, 142, 1208, 401]),
];

/// A graphics unit's card's parts as the page opens, measured in the mock on
/// 2026-10-31: the head from 102.64, the row of readings from 141.94 and
/// the groups from 272.34 down to the status bar.
const GRAPHICS_BOXES: &[(&str, [u32; 4])] = &[
    ("head", [233, 102, 1208, 142]),
    ("keys", [233, 142, 1208, 272]),
    ("groups", [233, 273, 1208, 703]),
];

/// The processor card's parts as the page opens, measured in the mock on
/// 2026-10-31.
const PROCESSOR_BOXES: &[(&str, [u32; 4])] = &[
    ("head", [233, 102, 1208, 142]),
    ("keys", [233, 142, 1208, 272]),
    ("cores", [233, 273, 1208, 729]),
];

/// The events page's two cards and the folder's line as it opens, measured
/// in the mock on 2026-10-31: 232, 140.08 to 1209, 221.50; 233.50 to 375.44;
/// 387.44 to 647.05, 411.44.
const EVENTS_BOXES: &[(&str, [u32; 4])] = &[
    ("state card", [232, 140, 1209, 222]),
    ("events card", [232, 233, 1209, 376]),
    ("folder", [232, 387, 648, 412]),
];

/// The overview's hour in a picture of `width` by `height` pixels, drawn at
/// `scale` pixels per point, as `[left, top, right, bottom]`: where it was
/// drawn, rounded to whole pixels and cut to the picture. `None` where
/// nothing of it is inside the picture.
fn hour_box(hour: Rect, scale: f32, (width, height): (u32, u32)) -> Option<[u32; 4]> {
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "not below nought, and the frame's lengths are a few thousand pixels"
    )]
    let pixel = |at: f32, most: u32| ((at * scale).round().max(0.0) as u32).min(most);
    let [left, right] = [hour.min.x, hour.max.x].map(|x| pixel(x, width));
    let [top, bottom] = [hour.min.y, hour.max.y].map(|y| pixel(y, height));
    (left < right && top < bottom).then_some([left, top, right, bottom])
}

/// What of a shot's picture is written and compared: for a shot of the
/// overview's hour the hour alone, cut out where it was drawn
/// ([`hour_box`]); for any other, or where the hour was not drawn, the
/// whole window. With the box the hour was cut out at, where it was.
///
/// The same whether an earlier picture is there or not, so that a picture
/// kept by `-Keep` is of the size the next run cuts.
fn compared_part(
    shot: &Shot,
    whole: RgbaImage,
    hour: Option<Rect>,
) -> (RgbaImage, Option<[u32; 4]>) {
    let cut = hour
        .filter(|_| shot.charts)
        .and_then(|hour| hour_box(hour, shot.scale, whole.dimensions()));
    match cut {
        Some([left, top, right, bottom]) => (
            image::imageops::crop_imm(&whole, left, top, right - left, bottom - top).to_image(),
            cut,
        ),
        None => (whole, None),
    }
}

/// How far down the hour cut out its charts' heads reach, the line under
/// them included: measured in the nine pictures of the hour on 2026-12-05,
/// the heads' band from the panels' edge at 0 to the line at 34.
const HOUR_HEADS: u32 = 35;

/// The regions of the hour cut out `width` by `height` ([`compared_part`]):
/// the band of both charts' heads, and each chart under it, parted at half
/// the width. Measured in the same pictures, 977 wide: the panels from 0 to
/// 482 and from 495 to 976, the half at 488 in the gap between them.
fn hour_regions(width: u32, height: u32) -> Vec<(&'static str, [u32; 4])> {
    let heads = HOUR_HEADS.min(height);
    let half = width / 2;
    vec![
        ("heads", [0, 0, width, heads]),
        ("temperatures", [0, heads, half, height]),
        ("speeds", [half, heads, width, height]),
    ]
}

/// Where the pictures go: `target/pictures/<side>/`.
fn folder(side: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../target/pictures")
        .join(side)
}

/// The window's content for this model, drawn as the window draws it -
/// `run_ui` on the whole of it, no margin of a test's own - at the shot's
/// size, in the shot's state.
///
/// What the frame asks the service between the passes is answered as the
/// event loop answers it: the strip with the log and the log page ask for
/// their lines as they open, and get what the made-up service says at the
/// shot's instant (`mock::log_at`); the pages ask for the drives, the interfaces and the
/// programs, and get what it answers at the shot's second
/// (`mock::answer_at`).
///
/// Says where the overview's hour was drawn as well, for a shot of the hour
/// alone, which is drawn scrolled until the hour stands at the top of the
/// page's column.
fn render(model: &Model, shot: &Shot) -> Result<(RgbaImage, Option<Rect>), String> {
    render_with(&mut WgpuTestRenderer::new(), model, shot)
}

/// [`render`] with a renderer that may have drawn other shots before.
fn render_with(
    renderer: &mut WgpuTestRenderer,
    model: &Model,
    shot: &Shot,
) -> Result<(RgbaImage, Option<Rect>), String> {
    let ctx = egui::Context::default();
    let (output, hour) = drawn(model, shot, &ctx, |output| {
        renderer.handle_delta(&mut output.textures_delta);
    });
    renderer
        .render(&ctx, &output)
        .map(|picture| (picture, hour))
}

/// The passes [`render`] draws a shot with, on `ctx`, each pass's output
/// handed to `each` (its textures to the renderer); gives the last pass's
/// output and where the overview's hour was drawn.
fn drawn(
    model: &Model,
    shot: &Shot,
    ctx: &egui::Context,
    each: impl FnMut(&mut egui::FullOutput),
) -> (egui::FullOutput, Option<Rect>) {
    let (output, state) = drawn_in(model, shot, ctx, each);
    (output, state.overview.hour_at)
}

/// [`drawn`], giving the frame's state after the last pass as well, for a
/// pass more on it.
#[expect(
    clippy::too_many_lines,
    reason = "the passes, the presses and the answers in the order a person makes them"
)]
fn drawn_in(
    model: &Model,
    shot: &Shot,
    ctx: &egui::Context,
    mut each: impl FnMut(&mut egui::FullOutput),
) -> (egui::FullOutput, State) {
    let mut state = shot.state(model);
    if let Some(kind) = shot.lines {
        state.overview.history.sheet = Some(kind);
    }
    look::apply(ctx, state.dark());
    look::show(ctx, &state.ground_palette());
    // Nothing moves: every transition at its end, as a picture is taken
    // once the transitions have run and the toasts with their animations
    // finished.
    look::hold_still(ctx, true);
    // No caret in a text field, so that a picture does not depend on the
    // caret's blink.
    for theme in [egui::Theme::Dark, egui::Theme::Light] {
        ctx.style_mut_of(theme, |style| {
            style.visuals.text_cursor.stroke.color = egui::Color32::TRANSPARENT;
        });
    }
    // The pointer where the shot brings it, the clock run on `later`
    // seconds for a tip to open under it.
    let input_at = |later: f64| shot.input(later);
    let input = || input_at(0.0);
    // Twice: the first pass loads the fonts and lays out what a second pass
    // may lay out differently once it knows the sizes.
    let mut output = ctx.run_ui(input(), |ui| {
        crate::app::content(ui, model, &mut state, Window::default());
    });
    each(&mut output);
    // The point moved once the page has read the configuration, its key
    // pressed once the page stands.
    if let Some(curve) = shot.curve {
        crate::pages::curve_editor::chosen(&mut state, curve);
    }
    if let Some(kind) = shot.kind {
        crate::pages::curve_editor::retyped(&mut state, model, kind);
    }
    if shot.nudged {
        crate::pages::curve_editor::nudged(&mut state);
    }
    if shot.closed {
        state.closing.requested(&state.curve_editor.curves);
    }
    if shot.quitting {
        let _ = state.quit_requested();
    }
    if let Some(what) = shot.curves {
        crate::pages::curve_editor::pictured(&mut state, what);
    }
    if let Some(sensor) = shot.sensor {
        crate::pages::curve_editor::chosen_sensor(&mut state, sensor);
    }
    if !shot.fans.is_empty() {
        crate::pages::curve_editor::assigned(&mut state, shot.fans);
    }
    if shot.unfolded {
        crate::pages::curve_editor::unfolded(&mut state);
    }
    if shot.own {
        crate::pages::settings::own(&mut state);
    }
    // The table of measured points opened by its summary.
    if let Some(DialogShot::Calibration(control, BenchShot::Table)) = shot.dialog {
        crate::dialogs::calibration::open_table(ctx, control);
    }
    if let Some(what) = shot.setup {
        let words = crate::mock::workbench_after(
            shot.instant,
            shot.seconds,
            shot.after_ms,
            shot.address,
            &*shot.speech(),
            shot.steps,
        );
        crate::pages::setup_wizard::pictured(&mut state, model, what, &words);
    }
    let mut handed = !shot.handover;
    // Answered until nothing is asked any more, and once more drawn with the
    // answers; a shot of the hour scrolled until the hour stands where it
    // is measured.
    for _ in 0..6 {
        let lines = state.take_line_asks();
        for ask in &lines {
            let answer = crate::mock::log_at(shot.instant, ask.level.word(), &*shot.speech());
            state.lines_landed(*ask, answer, model.connected);
        }
        // The strip's newest line pressed once the strip holds its lines.
        if !handed
            && let Some(feed) = state.strip.feed()
            && let Some(line) = feed.entries().last().cloned()
        {
            state.wanted_line = Some(crate::logs::LineWish {
                line,
                level: feed.least(),
            });
            state.go(shell::route::Page::Logs);
            handed = true;
        }
        let asked = state.take_requests();
        let errands = state.take_errands();
        // A shot of the hour goes on until its scroll has settled with the
        // answers above it.
        if lines.is_empty() && asked.is_empty() && errands.is_empty() && handed && !shot.charts {
            break;
        }
        answer_errands(&mut state, shot, errands);
        for request in asked {
            let answer = crate::mock::answer_after(
                shot.instant,
                shot.seconds,
                shot.after_ms,
                shot.address,
                &*shot.speech(),
                shot.steps,
                request.method,
                request.params,
            )
            .map_err(crate::bridge::Failure::refused);
            state.answered(request.reply, &answer);
        }
        // To the foot again once the answers made the page longer.
        if shot.bottom {
            state.scroll.1 = f32::MAX;
        }
        if shot.charts
            && let Some(hour) = state.overview.hour_at
        {
            // An element scrolled into sight, as measured on 2026-10-30: its
            // top to the top of the page area, by whole pixels, and no
            // further than the page area scrolls - the hour stood at 205.03
            // with the page scrolled to its foot, 684 px.
            let main = shell::regions(
                Rect::from_min_size(Pos2::ZERO, shot.size),
                Shape::at(shot.size.x, shot.folded),
                shell::least_header(shot.size.x),
            )
            .main;
            state.scroll = (
                Some(shell::route::Page::Overview),
                (state.scroll.1 + hour.min.y - main.min.y).round(),
            );
        }
        let mut output = ctx.run_ui(input(), |ui| {
            crate::app::content(ui, model, &mut state, Window::default());
        });
        each(&mut output);
    }
    // The pointer resting on what it was brought to, the clock running on
    // 400 ms after it.
    let rested = if shot.hover.is_some() { 0.4 } else { 0.0 };
    if shot.hover.is_some() {
        for step in [0.1, 0.2, 0.3] {
            let mut output = ctx.run_ui(input_at(step), |ui| {
                crate::app::content(ui, model, &mut state, Window::default());
            });
            each(&mut output);
        }
    }
    let mut output = ctx.run_ui(input_at(rested), |ui| {
        crate::app::content(ui, model, &mut state, Window::default());
    });
    each(&mut output);
    (output, state)
}

/// What the pages ask of Windows, the made-up Windows answers at the
/// shot's moment (`mock::errand_at`).
fn answer_errands(
    state: &mut State,
    shot: &Shot,
    errands: Vec<(crate::requests::Errand, crate::requests::Reply)>,
) {
    for (errand, reply) in errands {
        let answer = crate::mock::errand_at(
            shot.instant,
            shot.seconds,
            shot.after_ms,
            shot.address,
            errand,
        );
        state.answered(reply, &answer);
    }
}

/// How two pictures differ: the share of their pixels apart by more than
/// [`TOLERANCE`], and a picture of the earlier one in grey with those pixels
/// in red. `None` where the two are not of one size.
fn difference(reference: &RgbaImage, ours: &RgbaImage) -> Option<(f64, RgbaImage)> {
    let (apart, picture) = apart_by(reference, ours, TOLERANCE)?;
    let all = u64::from(reference.width()) * u64::from(reference.height());
    #[expect(
        clippy::cast_precision_loss,
        reason = "a picture's pixels are counted exactly in an f64"
    )]
    let share = apart as f64 / all.max(1) as f64;
    Some((share, picture))
}

/// How many pixels of two pictures are apart by more than `tolerance` in a
/// channel of their colour, and a picture of the first in grey with those
/// pixels in red. `None` where the two are not of one size.
fn apart_by(reference: &RgbaImage, ours: &RgbaImage, tolerance: u8) -> Option<(u64, RgbaImage)> {
    if reference.dimensions() != ours.dimensions() {
        return None;
    }
    let mut picture = RgbaImage::new(reference.width(), reference.height());
    let mut apart = 0_u64;
    for (x, y, theirs) in reference.enumerate_pixels() {
        let mine = ours.get_pixel(x, y);
        let parted = theirs
            .0
            .iter()
            .zip(mine.0)
            .take(3)
            .any(|(a, b)| a.abs_diff(b) > tolerance);
        let grey = u8::try_from(
            (u16::from(theirs[0]) + u16::from(theirs[1]) + u16::from(theirs[2])) / 6 + 64,
        )
        .unwrap_or(u8::MAX);
        let pixel = if parted {
            apart += 1;
            Rgba([230, 30, 40, 255])
        } else {
            Rgba([grey, grey, grey, 255])
        };
        picture.put_pixel(x, y, pixel);
    }
    Some((apart, picture))
}

/// The share of the pixels of a region that are apart by more than
/// [`TOLERANCE`]; `None` where the region is not inside both pictures.
fn share_in(
    reference: &RgbaImage,
    ours: &RgbaImage,
    [left, top, right, bottom]: [u32; 4],
) -> Option<f64> {
    let (width, height) = reference.dimensions();
    if ours.dimensions() != (width, height)
        || right > width
        || bottom > height
        || left >= right
        || top >= bottom
    {
        return None;
    }
    let mut apart = 0_u64;
    for y in top..bottom {
        for x in left..right {
            let (theirs, mine) = (reference.get_pixel(x, y), ours.get_pixel(x, y));
            if theirs
                .0
                .iter()
                .zip(mine.0)
                .take(3)
                .any(|(a, b)| a.abs_diff(b) > TOLERANCE)
            {
                apart += 1;
            }
        }
    }
    let all = u64::from(right - left) * u64::from(bottom - top);
    #[expect(
        clippy::cast_precision_loss,
        reason = "a picture's pixels are counted exactly in an f64"
    )]
    let share = apart as f64 / all as f64;
    Some(share)
}

/// Draws every shot, and compares it with an earlier picture of it where
/// one was put in `target/pictures/reference/`: the whole picture, and each
/// region of the frame by itself. A shot of the overview's hour is written
/// and compared as the hour alone, with regions of its own
/// ([`compared_part`]). Prints one line per shot; fails only where
/// something could not be drawn or written - how far the two are apart is
/// the report's business, not a verdict.
#[test]
#[ignore = "draws with wgpu; run by scripts\\compare-pictures.ps1"]
#[expect(
    clippy::print_stdout,
    reason = "the lines it prints are the comparison's report"
)]
fn every_picture_beside_an_earlier_one() {
    for side in ["egui", "difference"] {
        std::fs::create_dir_all(folder(side)).expect("the folder is made");
    }
    // `HWCOCKPIT_SHOTS` keeps the shots whose name holds it, for a look at
    // one page while it is built; every shot is drawn without it.
    let only = std::env::var("HWCOCKPIT_SHOTS").ok();
    for shot in SHOTS {
        if only
            .as_deref()
            .is_some_and(|only| !shot.name.contains(only))
        {
            continue;
        }
        let speech = shot.speech();
        let model = crate::mock::model_after(
            shot.instant,
            shot.seconds,
            shot.after_ms,
            shot.address,
            &*speech,
            shot.steps,
        )
        .expect("the made-up service answers");
        let (whole, hour) = render(&model, shot).expect("the window is drawn");
        let file = format!("{}.png", shot.name);
        let (ours, cut) = compared_part(shot, whole, hour);
        ours.save(folder("egui").join(&file))
            .expect("the picture is written");

        let Ok(reference) = image::open(folder("reference").join(&file)) else {
            println!("{:<16} no earlier picture", shot.name);
            continue;
        };
        let reference = reference.to_rgba8();
        match difference(&reference, &ours) {
            Some((share, picture)) => {
                picture
                    .save(folder("difference").join(&file))
                    .expect("the difference is written");
                println!(
                    "{:<16} {:>6.2} % of the pixels apart",
                    shot.name,
                    share * 100.0
                );
                let regions = if cut.is_some() {
                    let (width, height) = reference.dimensions();
                    hour_regions(width, height)
                } else {
                    shot.regions()
                };
                for (region, rect) in regions {
                    if let Some(share) = share_in(&reference, &ours, rect) {
                        println!("{:<16}   {:<12} {:>6.2} %", "", region, share * 100.0);
                    }
                }
                // A box that has come to lie outside the picture is said, so
                // that it is measured anew rather than dropped unseen.
                for (name, rect) in shot.boxes {
                    match share_in(&reference, &ours, *rect) {
                        Some(share) => {
                            println!("{:<16}   {:<12} {:>6.2} % (box)", "", name, share * 100.0);
                        }
                        None => println!("{:<16}   {:<12} outside the picture (box)", "", name),
                    }
                }
            }
            None => println!(
                "{:<16} sizes differ: reference {:?}, egui {:?}",
                shot.name,
                reference.dimensions(),
                ours.dimensions()
            ),
        }
    }
}

/// Every shot drawn as a screen reader is given it (`shell/access.rs`):
/// AccessKit's consumer takes each tree - the one UI Automation is handed,
/// which refuses a node twice or one without a parent -, and every control
/// that takes a press or the keyboard is named, by its words or its label.
/// `HWCOCKPIT_TREE` prints what a screen reader walks in the shots whose name
/// holds it.
#[test]
#[expect(
    clippy::print_stdout,
    reason = "the tree of a shot, printed where it is asked for"
)]
fn every_shot_s_tree_is_whole_and_names_its_controls() {
    use egui::accesskit::{Action, Role};
    use egui_kittest::kittest::AccessKitNode;

    fn unnamed(node: &AccessKitNode<'_>, into: &mut Vec<String>) {
        for child in node.children() {
            if child.is_hidden() {
                continue;
            }
            let data = child.data();
            let acts = data.supports_action(Action::Click) || data.supports_action(Action::Focus);
            let named = child.label().is_some_and(|label| !label.trim().is_empty());
            // A label is its text, and a row of a grid is read cell by cell.
            if acts && !named && !matches!(child.role(), Role::Label | Role::Row) {
                let place = child.bounding_box().map_or_else(String::new, |rect| {
                    format!("at {:.0}, {:.0}", rect.x0, rect.y0)
                });
                into.push(format!("{:?} {place}", child.role()));
            }
            unnamed(&child, into);
        }
    }

    let print = std::env::var("HWCOCKPIT_TREE").ok();
    let only = std::env::var("HWCOCKPIT_SHOTS").ok();
    let shots: Vec<&Shot> = SHOTS
        .iter()
        .filter(|shot| only.as_deref().is_none_or(|only| shot.name.contains(only)))
        .collect();
    // A few at a time, each shot on a context of its own: the window's
    // passes are what takes the time.
    let threads = std::thread::available_parallelism().map_or(1, |count| count.get().min(6));
    let chunk = shots.len().div_ceil(threads).max(1);
    let (missing, printed): (Vec<String>, Vec<String>) = std::thread::scope(|scope| {
        let running: Vec<_> = shots
            .chunks(chunk)
            .map(|part| scope.spawn(|| trees_of(part, print.as_deref(), unnamed)))
            .collect();
        running
            .into_iter()
            .map(|thread| thread.join().expect("the shots are drawn"))
            .fold(
                (Vec::new(), Vec::new()),
                |(mut missing, mut printed), (more, lines)| {
                    missing.extend(more);
                    printed.extend(lines);
                    (missing, printed)
                },
            )
    });
    for line in printed {
        println!("{line}");
    }
    assert!(
        missing.is_empty(),
        "{} unnamed: {missing:#?}",
        missing.len()
    );
}

/// What a screen reader is told beyond the controls' names, in the shots that
/// show it: the elevated controls pointing at the page's sentence that
/// Windows will ask and the service's band a region; the connection panel's
/// start button at the line that Windows will ask; the power plan's badge
/// named by what it is; a graphics unit's card, groups and hour headed in
/// order; the programs a list named by its heading; "fehlt" behind the info
/// page's dash.
#[test]
#[expect(
    clippy::too_many_lines,
    reason = "one look into each of seven shots, each with what it should be told"
)]
fn what_the_screen_reader_is_told_beyond_the_names_of_the_controls() {
    use egui::accesskit::Role;
    use egui_kittest::kittest::{AccessKitNode, State};

    /// Each node read: its role, name, description and level.
    type Node = (Role, String, Option<String>, Option<usize>);

    fn walk(node: &AccessKitNode<'_>, into: &mut Vec<Node>) {
        for child in node.children() {
            if child.is_hidden() {
                continue;
            }
            into.push((
                child.role(),
                child.label().unwrap_or_default(),
                child.description(),
                child.data().level(),
            ));
            walk(&child, into);
        }
    }

    let nodes = |name: &str| -> Vec<Node> {
        let shot = SHOTS
            .iter()
            .find(|shot| shot.name == name)
            .unwrap_or_else(|| panic!("a shot {name}"));
        let speech = shot.speech();
        let model = crate::mock::model_after(
            shot.instant,
            shot.seconds,
            shot.after_ms,
            shot.address,
            &*speech,
            shot.steps,
        )
        .unwrap_or_else(|| panic!("{name}: the made-up service answers"));
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        let (mut output, _) = drawn(&model, shot, &ctx, |output| output.textures_delta.clear());
        let update = output
            .platform_output
            .accesskit_update
            .take()
            .unwrap_or_else(|| panic!("{name}: a tree"));
        let mut all = Vec::new();
        walk(&State::new(update).root(), &mut all);
        all
    };
    let speech = Speech::new(Locale::restore(Some("de"), None, "de-DE"));
    let described = |all: &[Node], role: Role, with: &str| {
        all.iter().any(|(each, _, description, _)| {
            *each == role
                && description
                    .as_deref()
                    .is_some_and(|said| said.contains(with))
        })
    };

    let service = nodes("service-dark");
    assert!(
        service
            .iter()
            .any(|(role, name, _, _)| *role == Role::Region && name == speech.service_standing()),
        "{service:#?}"
    );
    assert!(
        described(&service, Role::Button, speech.elevation_why()),
        "{service:#?}"
    );

    let offline = nodes("offline-dark");
    assert!(
        described(&offline, Role::Button, speech.service_start_asks()),
        "{offline:#?}"
    );

    let processor = nodes("processor-dark");
    let plan = format!("{}: ", speech.power_plan());
    assert!(
        processor
            .iter()
            .any(|(role, name, _, _)| *role == Role::Label && name.starts_with(&plan)),
        "{processor:#?}"
    );

    let graphics = nodes("graphics-integrated-dark");
    let headings: Vec<(usize, &str)> = graphics
        .iter()
        .filter(|(role, ..)| *role == Role::Heading)
        .map(|(_, name, _, level)| (level.unwrap_or_default(), name.as_str()))
        .collect();
    let levels: Vec<usize> = headings.iter().map(|(level, _)| *level).collect();
    assert_eq!(levels.first(), Some(&1), "{headings:?}");
    assert_eq!(levels.get(1), Some(&2), "{headings:?}");
    assert!(
        levels.iter().skip(2).all(|level| *level == 3),
        "{headings:?}"
    );
    assert!(
        headings
            .iter()
            .any(|(_, name)| *name == speech.graphics_history()),
        "{headings:?}"
    );
    // Every region it has is named.
    assert!(
        graphics
            .iter()
            .filter(|(role, ..)| *role == Role::Region)
            .all(|(_, name, ..)| !name.is_empty())
    );

    let memory = nodes("memory-dark");
    assert!(
        memory
            .iter()
            .any(|(role, name, _, _)| *role == Role::List && name == speech.programs_head()),
        "{memory:#?}"
    );

    let info = nodes("info-older-dark");
    assert!(
        info.iter()
            .any(|(role, name, _, _)| *role == Role::Label && name == speech.value_missing()),
        "{info:#?}"
    );
}

/// The trees of some shots, as [`every_shot_s_tree_is_whole_and_names_its_controls`]
/// looks at them: what is unnamed in each, and the tree of those `print` names.
fn trees_of(
    shots: &[&Shot],
    print: Option<&str>,
    unnamed: fn(&egui_kittest::kittest::AccessKitNode<'_>, &mut Vec<String>),
) -> (Vec<String>, Vec<String>) {
    use egui_kittest::kittest::State;
    let mut missing = Vec::new();
    let mut printed = Vec::new();
    for shot in shots {
        let speech = shot.speech();
        let Some(model) = crate::mock::model_after(
            shot.instant,
            shot.seconds,
            shot.after_ms,
            shot.address,
            &*speech,
            shot.steps,
        ) else {
            missing.push(format!("{}: the made-up service did not answer", shot.name));
            continue;
        };
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        let (mut output, _) = drawn(&model, shot, &ctx, |output| output.textures_delta.clear());
        shell::access::steer(&ctx, &mut output.platform_output);
        let Some(update) = output.platform_output.accesskit_update.take() else {
            missing.push(format!(
                "{}: no tree, with a screen reader asking",
                shot.name
            ));
            continue;
        };
        let state = State::new(update);
        if print.is_some_and(|print| shot.name.contains(print)) {
            printed.push(shot.name.to_owned());
            for (depth, role, name) in shell::access::tests::spoken(&state) {
                printed.push(format!(
                    "{:indent$}{role:?} {name:?}",
                    "",
                    indent = depth * 2
                ));
            }
        }
        let mut here = Vec::new();
        unnamed(&state.root(), &mut here);
        missing.extend(
            here.into_iter()
                .map(|what| format!("{}: {what}", shot.name)),
        );
    }
    (missing, printed)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_pixel_within_the_tolerance_is_not_apart() {
        let reference = RgbaImage::from_pixel(4, 2, Rgba([100, 100, 100, 255]));
        let mut ours = reference.clone();
        ours.put_pixel(0, 0, Rgba([100 + TOLERANCE, 100, 100, 255]));
        ours.put_pixel(1, 0, Rgba([100, 100 - TOLERANCE - 1, 100, 255]));
        let (share, picture) = difference(&reference, &ours).expect("one size");
        assert!((share - 1.0 / 8.0).abs() < 1e-12, "{share}");
        assert_eq!(picture.get_pixel(1, 0), &Rgba([230, 30, 40, 255]));
        assert_ne!(picture.get_pixel(0, 0), &Rgba([230, 30, 40, 255]));
    }

    #[test]
    fn a_region_counts_its_own_pixels_only() {
        let reference = RgbaImage::from_pixel(4, 4, Rgba([0, 0, 0, 255]));
        let mut ours = reference.clone();
        ours.put_pixel(0, 0, Rgba([255, 0, 0, 255]));
        ours.put_pixel(3, 3, Rgba([255, 0, 0, 255]));
        let share = share_in(&reference, &ours, [0, 0, 2, 2]).expect("inside");
        assert!((share - 0.25).abs() < 1e-12, "{share}");
        assert!(share_in(&reference, &ours, [0, 0, 5, 2]).is_none());
    }

    /// The regions of every shot cover its picture, each pixel once.
    #[test]
    fn the_regions_cover_the_picture_once() {
        for shot in SHOTS {
            #[expect(
                clippy::cast_possible_truncation,
                clippy::cast_sign_loss,
                reason = "the size is whole"
            )]
            let (width, height) = (shot.size.x as u32, shot.size.y as u32);
            assert!(
                covered_once(width, height, &shot.regions()),
                "{}",
                shot.name
            );
        }
    }

    /// Whether `regions` cover a picture `width` by `height`, each pixel once.
    fn covered_once(width: u32, height: u32, regions: &[(&str, [u32; 4])]) -> bool {
        let mut covered = vec![0_u8; (width * height) as usize];
        for (_, [left, top, right, bottom]) in regions {
            for y in *top..*bottom {
                for x in *left..*right {
                    covered[(y * width + x) as usize] += 1;
                }
            }
        }
        covered.iter().all(|count| *count == 1)
    }

    /// The hour's regions cover the hour cut out, each pixel once, at the
    /// heights it comes out at, and the heads end under their line.
    #[test]
    fn the_hour_s_regions_cover_it_once() {
        for (width, height) in [(977, 264), (977, 288), (976, 20)] {
            let regions = hour_regions(width, height);
            assert!(covered_once(width, height, &regions), "{width} by {height}");
        }
        assert_eq!(
            hour_regions(977, 264),
            vec![
                ("heads", [0, 0, 977, 35]),
                ("temperatures", [0, 35, 488, 264]),
                ("speeds", [488, 35, 977, 264]),
            ]
        );
    }

    /// The regions are the boxes as measured.
    #[test]
    fn the_regions_are_as_measured() {
        let regions = |name: &str| {
            SHOTS
                .iter()
                .find(|shot| shot.name == name)
                .map(Shot::regions)
                .expect("the shot is listed")
        };
        assert_eq!(regions("overview-dark")[0].1, [0, 0, 1240, 53]);
        assert_eq!(regions("overview-dark")[1].1, [0, 53, 216, 730]);
        assert_eq!(regions("narrow-dark")[0].1, [0, 0, 1000, 92]);
        assert_eq!(regions("narrow-dark")[1].1, [0, 92, 56, 730]);
        assert_eq!(regions("folded-dark")[3].1, [56, 53, 1240, 730]);
        // The strip measured at 569 to 730 under the page (2026-10-30).
        assert_eq!(regions("strip-dark")[3].1, [216, 53, 1240, 569]);
        assert_eq!(regions("strip-dark")[4].1, [216, 569, 1240, 730]);
    }

    #[test]
    fn pictures_of_two_sizes_are_not_compared() {
        let reference = RgbaImage::new(4, 2);
        let ours = RgbaImage::new(2, 4);
        assert!(difference(&reference, &ours).is_none());
    }

    /// The hour's box is where it was drawn, in whole pixels at the shot's
    /// scale, and no further than the picture.
    #[test]
    fn the_hour_s_box_is_where_it_was_drawn_inside_the_picture() {
        let hour = |x: f32, y: f32, width: f32, height: f32| {
            Rect::from_min_size(egui::pos2(x, y), vec2(width, height))
        };
        let window = (1240, 760);
        assert_eq!(
            hour_box(hour(232.0, 52.4, 976.0, 298.0), 1.0, window),
            Some([232, 52, 1208, 350])
        );
        assert_eq!(
            hour_box(hour(232.0, 600.0, 976.0, 298.0), 1.0, window),
            Some([232, 600, 1208, 760])
        );
        assert_eq!(
            hour_box(hour(232.0, -20.0, 976.0, 50.0), 1.0, window),
            Some([232, 0, 1208, 30])
        );
        assert_eq!(
            hour_box(hour(232.0, 52.0, 976.0, 298.0), 2.0, (2480, 1520)),
            Some([464, 104, 2416, 700])
        );
        assert_eq!(
            hour_box(hour(232.0, 800.0, 976.0, 298.0), 1.0, window),
            None
        );
    }

    /// A shot of the hour is written as the hour alone whether an earlier
    /// picture is there or not, so that the picture `-Keep` keeps is of the
    /// size the next run compares; any other shot is the whole window.
    #[test]
    fn a_shot_of_the_hour_is_compared_as_the_hour_alone() {
        let shot = |name: &str| {
            SHOTS
                .iter()
                .find(|shot| shot.name == name)
                .expect("the shot is listed")
        };
        let mut whole = RgbaImage::from_pixel(1240, 760, Rgba([20, 20, 20, 255]));
        whole.put_pixel(232, 52, Rgba([200, 100, 50, 255]));
        let hour = Some(Rect::from_min_size(
            egui::pos2(232.0, 52.0),
            vec2(976.0, 298.0),
        ));

        let (kept, cut) = compared_part(shot("charts-dark"), whole.clone(), hour);
        assert_eq!(cut, Some([232, 52, 1208, 350]));
        assert_eq!(kept.dimensions(), (976, 298));
        assert_eq!(kept.get_pixel(0, 0), &Rgba([200, 100, 50, 255]));
        // The next run, drawing the same, compares with the kept one.
        let (again, _) = compared_part(shot("charts-dark"), whole.clone(), hour);
        let (share, _) = difference(&kept, &again).expect("one size");
        assert!(share.abs() < f64::EPSILON, "{share}");

        let (window, cut) = compared_part(shot("overview-dark"), whole.clone(), hour);
        assert_eq!((window.dimensions(), cut), ((1240, 760), None));
        let (unseen, cut) = compared_part(shot("charts-dark"), whole, None);
        assert_eq!((unseen.dimensions(), cut), ((1240, 760), None));
    }
}
