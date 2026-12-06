// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! What the frame keeps from frame to frame: the page on screen, the theme
//! chosen, the side bar's fold, the language and the unit, the strip with
//! the log, the zoom, the palette, the toasts, the tips and the keyboard.
//!
//! Owned by the event loop (`app.rs`), which reads it from `ui.json` when
//! the program starts and stores what changes, and handed to the frame on
//! every frame; the pictures make one for each shot (`pictures.rs`). The
//! choices - `theme`, `sidebar_folded`, `last_page`, `language`,
//! `temperature_unit`, `log_strip` and `zoom` in `preferences.rs` - are kept
//! in the words `ui.json` has always held them in, so that a file written
//! before is read as it was.

use super::focus::{Focus, Landing};
use super::palette::{Commands, Run};
use super::route::{Page, Route};
use super::start::Start;
use super::starting::Starting;
use super::strip::Strip;
use super::theme::ThemeChoice;
use super::toasts::Toasts;
use super::zoom::Zoom;
use crate::components::tip::Tips;
use crate::inventory::Inventory;
use crate::logs::LineWish;
use crate::look::{self, Palette};
use crate::model::Model;
use crate::notify::Press;
use crate::preferences::{LogStrip, Notifications, Preferences, SensorMarks, SensorTree};
use crate::requests::{Answer, Reply, Requests};
use crate::words::Speech;
use crate::words::locale::{Language, Unit, display_tag};

/// A choice that is to be stored in `ui.json`.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Keep {
    /// The theme chosen.
    Theme(ThemeChoice),
    /// The fold chosen, never what the width drew (`sidebar_folded_set`).
    Folded(bool),
    /// The address on screen (`last_page_set`).
    LastPage(String),
    /// The language chosen (`language_set`).
    Language(Language),
    /// The unit chosen (`temperature_unit_set`).
    Unit(Unit),
    /// The two notifications, both as the settings page leaves them
    /// (`notifications_set`).
    Notifications(Notifications),
    /// The strip with the log as it was chosen (`log_strip_set`).
    LogStrip(LogStrip),
    /// The zoom, once it has stood still (`zoom_set`, `zoom_to`).
    Zoom(f64),
    /// The sensors page's favourites and hidden sensors, both lists whole
    /// (`sensor_marks_set`).
    SensorMarks(SensorMarks),
    /// What of the sensors page's tree was opened and folded by hand
    /// (`sensor_tree_set`).
    SensorTree(SensorTree),
    /// The shape the processor page's groups are drawn in
    /// (`processor_groups_set`).
    ProcessorGroups(crate::words::GroupShape),
    /// The overview's charts' lines, every kind at once (`chart_lines_set`,
    /// ADR-0093).
    ChartLines(String),
    /// The span chosen for each chart, the whole map (ADR-0293).
    ChartSpans(std::collections::BTreeMap<String, u32>),
    /// Where a wireless card's connection was last seen (ADR-0280): the
    /// whole list, one entry per card.
    WirelessBands(Vec<crate::preferences::SeenBand>),
    /// The number of the notice read before the setup (ADR-0286,
    /// `notice_understood`).
    Notice(u32),
}

impl Keep {
    /// Writes the choice into the preferences, and nothing else.
    pub(crate) fn apply(self, preferences: &mut Preferences) {
        match self {
            Self::Theme(choice) => preferences.theme = Some(choice.word().to_owned()),
            Self::Folded(folded) => preferences.sidebar_folded = Some(folded),
            Self::LastPage(address) => preferences.last_page = Some(address),
            Self::Language(language) => preferences.language = Some(language.code().to_owned()),
            Self::Unit(unit) => preferences.temperature_unit = Some(unit.word().to_owned()),
            Self::Notifications(wanted) => preferences.set_notifications(wanted),
            Self::LogStrip(strip) => preferences.log_strip = Some(strip),
            Self::Zoom(factor) => preferences.zoom = Some(factor),
            Self::SensorMarks(marks) => preferences.set_sensor_marks(marks),
            Self::SensorTree(tree) => preferences.sensor_tree = Some(tree),
            Self::ProcessorGroups(shape) => {
                preferences.processor_groups = Some(shape.stored().to_owned());
            }
            Self::ChartLines(lines) => preferences.chart_lines = Some(lines),
            Self::ChartSpans(spans) => preferences.chart_spans = Some(spans),
            Self::WirelessBands(bands) => preferences.wireless_bands = Some(bands),
            Self::Notice(number) => preferences.notice_read = Some(number),
        }
    }

    /// Whether the choice changes what the window and the tray say.
    pub(crate) fn speaks(&self) -> bool {
        matches!(self, Self::Language(_) | Self::Unit(_))
    }
}

/// The frame's state.
#[derive(Debug, Default)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "each is one choice or one open part of the frame, kept apart"
)]
pub(crate) struct State {
    /// The page on screen and the way back to the others.
    pub(crate) route: Route,
    /// The theme chosen.
    pub(crate) theme: ThemeChoice,
    /// Whether the side bar was folded by hand (`side.chosen`); a window
    /// narrower than the labels need folds it whatever this says.
    pub(crate) folded: bool,
    /// Whether Windows is in its dark mode, which "System" follows.
    pub(crate) system_dark: bool,
    /// The contrast theme Windows forces its colours in, and whether it
    /// lets the window animate (`look::Asked`).
    pub(crate) asked: look::Asked,
    /// The catalogue the window speaks, with its language, tag and unit: what
    /// `ui.json` stores, or the Windows display language where it stores no
    /// language.
    pub(crate) speech: Speech,
    /// The theme switch's button Tab stops at: the chosen one, and the one
    /// the arrow keys last went to (measured on 2026-10-30).
    pub(crate) theme_stop: ThemeChoice,
    /// The keyboard in the frame.
    pub(crate) focus: Focus,
    /// The start screen of the window on screen, until it has gone
    /// (ADR-0156); none in a window that never showed one.
    pub(crate) start: Option<Start>,
    /// Where a press of "Dienst starten" stands. Not begun again with a
    /// window opened from the tray: a run under way is still under way.
    pub(crate) starting: Starting,
    /// The strip with the log at the foot of the window (ADR-0126).
    pub(crate) strip: Strip,
    /// The line pressed in the strip, for the log page to pick once it
    /// stands; the page takes it as it holds
    /// its feed (`Logs::hold`).
    pub(crate) wanted_line: Option<LineWish>,
    /// What the log page keeps while it is on screen: its feed, its search,
    /// its pick (`pages/logs.rs`).
    pub(crate) logs: crate::pages::logs::Logs,
    /// How far the window is zoomed.
    pub(crate) zoom: Zoom,
    /// Whether the zoom's field over the status bar is open.
    pub(crate) zoom_field: bool,
    /// Whether the zoom button's tip keeps quiet: from the field's opening
    /// until the pointer comes to the button anew or the keyboard has left
    /// it (`hushed`).
    pub(crate) zoom_hushed: bool,
    /// The command palette.
    pub(crate) command_palette: Commands,
    /// The receipts on screen.
    pub(crate) toasts: Toasts,
    /// The window's one tip at a time.
    pub(crate) tips: Tips,
    /// What the overview keeps from frame to frame: its hour's pick and its
    /// board's choice (`pages/overview.rs`).
    pub(crate) overview: crate::pages::overview::Overview,
    /// The span chosen for each chart, on every page (ADR-0293): kept in
    /// `ui.json` as `chart_spans` ([`State::choose_span`]).
    pub(crate) spans: crate::charts::spans::Spans,
    /// What the sensors page keeps from frame to frame: its marks, its
    /// tree's folds, its pick and its sorts (`pages/sensors.rs`).
    pub(crate) sensors: crate::pages::sensors::Sensors,
    /// What the events page keeps from frame to frame: its answer, its tier
    /// and its asks (`pages/events.rs`).
    pub(crate) events: crate::pages::events::Events,
    /// What the processor's page keeps: the shape of its groups
    /// (`pages/processor.rs`).
    pub(crate) processor: crate::pages::processor::Processor,
    /// What a graphics unit's page keeps while it is open: the line of the
    /// rested engines opened, the reading the chart's switch was turned to
    /// (`pages/graphics.rs`).
    pub(crate) graphics: crate::pages::graphics::Graphics,
    /// What the curve editor keeps: its draft, its stack, what it asks
    /// and what is chosen (`pages/curve_editor.rs`).
    pub(crate) curve_editor: crate::pages::curve_editor::CurveEditor,
    /// What was begun on the curve editor's page and not acted on yet: the questions for a new
    /// custom sensor, an input picked for one or for a mix curve, the fans ticked for a curve.
    /// Beside the page's state, which the page takes out for a frame, and through a window
    /// closed to the tray (ADR-0226).
    pub(crate) curve_picks: crate::curve_picks::CurvePicks,
    /// Which sections of a curve's settings are open on the curve editor's
    /// page, per section and not per curve: beside the page's state, and
    /// through a window closed to the tray, until the program ends (ADR-0275).
    pub(crate) curve_folds: crate::pages::curve_editor::Folds,
    /// What the page "Ausgänge" keeps: the question after a change, the
    /// change on its way, the form of a name (`pages/control.rs`).
    pub(crate) control: crate::pages::control::Control,
    /// The window's one identification of an output.
    pub(crate) identifications: crate::identify::Identifications,
    /// The window's one calibration of an output.
    pub(crate) calibrations: crate::calibration::Calibrations,
    /// The window's one proof run (ADR-0173).
    pub(crate) proofs: crate::proof::Proofs,
    /// The first-run setup, in place of the pages while it is open.
    pub(crate) setup: crate::setup::Setup,
    /// What the setup's steps keep while they are drawn: the questions
    /// asked as a step opens, the fields typed into (`pages/setup_wizard.rs`).
    pub(crate) setup_page: crate::pages::setup_wizard::SetupPage,
    /// The number of the notice this account has read before the setup,
    /// nought for none (ADR-0286; `ui.json`'s `notice_read`).
    pub(crate) notice_read: u32,
    /// What the service's page keeps: what Windows said, its clock, the
    /// picks on their way and the card "Zuletzt" (`pages/service.rs`).
    pub(crate) service: crate::pages::service::Service,
    /// The search for the networks in range, and which band is listed
    /// (ADR-0278). Both go when the window does.
    pub(crate) wireless: crate::pages::wireless::Wireless,
    /// Where each wireless card's connection was last seen, as
    /// `ui.json` holds it (ADR-0280): the band beside the channel on
    /// the network page comes from here.
    pub(crate) wireless_bands: Option<Vec<crate::preferences::SeenBand>>,
    /// What the settings page keeps: the registry's entry, the rule's pick
    /// and typing, the approved accounts' names and field, the changes on
    /// their way (`pages/settings.rs`).
    pub(crate) settings: crate::pages::settings::Settings,
    /// What the info page keeps: the two builds and the clock of the
    /// window's memory (`pages/info.rs`).
    pub(crate) info: crate::pages::info::Info,
    /// The programs that deliver sensors of their own, one list for the
    /// window (`consents.rs`, ADR-0214).
    pub(crate) consents: crate::consents::Consents,
    /// Every output to the BIOS and back, and the receipt of a hand-over,
    /// one for the window (`handover.rs`, ADR-0037, ADR-0244).
    pub(crate) handover: crate::handover::Handover,
    /// The three questions about the service and their answers, one for the
    /// window (`stopping.rs`, ADR-0129).
    pub(crate) stopping: crate::stopping::Stopping,
    /// Where a press of "Treiber installieren" stands, wherever it was made.
    pub(crate) installing: crate::installing::Installing,
    /// The saved copies and putting one back, one for the window
    /// (`backups.rs`, ADR-0069).
    pub(crate) backups: crate::backups::Backups,
    /// The export and the import, one for the window (`transfer.rs`,
    /// ADR-0023).
    pub(crate) transfer: crate::transfer::Transfer,
    /// The detailed report while it runs and until it is read, which
    /// outlasts a visit to another page (`pages/settings/detailed.rs`,
    /// ADR-0187).
    pub(crate) detailed: crate::pages::settings::detailed::Detailed,
    /// Which of the two Windows notifications are switched on (ADR-0106):
    /// read from `ui.json` with the rest, both on where nobody chose.
    pub(crate) notifications: Notifications,
    /// A place in the page the frame scrolls `main` to, its middle to
    /// `main`'s, set by
    /// a page as it draws.
    pub(crate) reveal: Option<egui::Rect>,
    /// How much of `main`'s foot the setup's bar covers this frame, its
    /// height, written by the setup: a control the
    /// keyboard reaches is brought into sight above it.
    pub(crate) foot_room: Option<f32>,
    /// Where the topmost toast's box begins this frame, in the window's
    /// points, none while no toast stands (`toast_stack::top`): a control
    /// the keyboard reaches is brought into sight above it.
    pub(crate) toast_top: Option<f32>,
    /// The pages' questions to the service, for the event loop to put
    /// (`requests.rs`).
    pub(crate) requests: Requests,
    /// What the pages ask the service for on a clock: the drives, the
    /// interfaces, the programs (`inventory.rs`).
    pub(crate) inventory: Inventory,
    /// How far the page in `main` is scrolled, in points, and the page it
    /// is of: a page opened anew starts at its top.
    pub(crate) scroll: (Option<Page>, f32),
    /// The window's title as it was last given to Windows; empty until the
    /// first frame names the page.
    pub(crate) window_title: String,
    /// Whether the window is minimised, as the frame was told this frame
    /// (`shell::Window::hidden`): nothing is asked on a clock then.
    pub(crate) hidden: bool,
    /// The time of the last frame drawn, in egui's seconds: when a zoom
    /// that waits to stand still is due (`Zoom::take_due`).
    pub(crate) now: f64,
    /// The list under the header's light: whether it stands, what this
    /// window acknowledged and what it asked (`messages.rs`, ADR-0105).
    pub(crate) messages: super::messages::Messages,
    /// Whether a press on a notification asked for that list, for the next
    /// frame that draws the header to open it (ADR-0245;
    /// `notification_pressed`). Outlasts a window opened anew for the press
    /// (`reopen`), whose header waits for its start screen to go.
    pub(crate) alarms_asked: bool,
    /// Whether the page is being drawn while its readings have stopped with the
    /// pipe still standing: its ink is the second one then, set by the frame
    /// round the page alone.
    pub(crate) stale: bool,
    /// The question when the window is closed or the program ended with a curve
    /// draft unsaved (`closing.rs`).
    pub(crate) closing: super::closing::Closing,
    /// Whether the palette's "HardwareCockpit beenden" was run with nothing
    /// unsaved, for the event loop to end the program as the tray's
    /// "Beenden" does (`take_quit`).
    quit: bool,
    /// Where Windows' window menu was asked for - a right click on the
    /// header, Alt+Space -, in the window's points, for the event loop to
    /// show (`take_window_menu`).
    window_menu: Option<egui::Pos2>,
    /// What changed and is still to be stored.
    kept: Vec<Keep>,
}

impl State {
    /// The state a window opens with, from what is stored. The theme's word
    /// and the address are read as stored (`ThemeChoice::from_stored`,
    /// `Route::restored`); Windows' own theme
    /// is the event loop's to say.
    pub(crate) fn from_preferences(preferences: &Preferences) -> Self {
        let theme = ThemeChoice::from_stored(preferences.theme.as_deref());
        Self {
            route: Route::restored(preferences.last_page.as_deref()),
            theme,
            folded: preferences.sidebar_folded.unwrap_or(false),
            speech: Speech::of(preferences),
            theme_stop: theme,
            strip: Strip::from_stored(preferences.log_strip),
            zoom: Zoom::from_stored(preferences.zoom),
            overview: crate::pages::overview::Overview::restored(
                preferences.chart_lines.as_deref(),
            ),
            spans: crate::charts::spans::Spans::restored(preferences.chart_spans.as_ref()),
            sensors: crate::pages::sensors::Sensors::restored(
                preferences.sensor_marks(),
                preferences.sensor_tree.clone(),
            ),
            processor: crate::pages::processor::Processor::restored(
                preferences.processor_groups.as_deref(),
            ),
            notifications: preferences.notifications(),
            wireless_bands: preferences.wireless_bands.clone(),
            notice_read: preferences.notice_read.unwrap_or(0),
            ..Self::default()
        }
    }

    /// The state of a window opened again from the tray: the history and
    /// the keyboard start again, on the page it was closed on; what the
    /// other pages kept went with the window.
    pub(crate) fn reopen(&mut self) {
        self.route = Route::restored(Some(&self.route.address()));
        self.focus = Focus::default();
        // The window is made anew, with the brand for its title.
        self.window_title.clear();
        self.theme_stop = self.theme;
        // The start screen shows each time the window opens.
        self.start = Some(Start::new());
        self.strip.reopen();
        self.wanted_line = None;
        // The palette, the field, the toasts and the tips went with the
        // window; what was run last went with it too, never kept longer.
        self.zoom_field = false;
        self.command_palette = Commands::default();
        self.toasts = Toasts::default();
        self.tips = Tips::default();
        // The sensors page's pick, sorts and switch were the page's; its
        // marks and folds outlast the window.
        self.sensors.reopen();
        // The events page asks again, as it was mounted anew.
        self.events.reopen();
        // A graphics unit's page opens closed and on its headline.
        self.graphics = crate::pages::graphics::Graphics::default();
        // The curve editor's store went with the page that held it; what
        // was begun beside it - an input picked for a mix curve among it -
        // stays (`curve_picks`, kept as it is; ADR-0226).
        self.curve_editor = crate::pages::curve_editor::CurveEditor::default();
        // The outputs' page and the window's identification went with it.
        self.control = crate::pages::control::Control::default();
        self.identifications = crate::identify::Identifications::default();
        // A speed sensor picked by hand in a calibration's dialog stays
        // (ADR-0226).
        self.calibrations = self.calibrations.reopened();
        // So does one picked in a proof run's dialog (ADR-0226).
        self.proofs = self.proofs.reopened();
        // The setup's store is the window's: it went with the window, and
        // "Später" with it.
        self.setup = crate::setup::Setup::default();
        self.setup_page = crate::pages::setup_wizard::SetupPage::default();
        // The service's page asks Windows and the service anew.
        self.service.reopen();
        // The log page is built anew, and asks anew.
        self.logs.reopen();
        // The settings page asks Windows anew.
        self.settings.reopen();
        // The info page asks its builds anew and starts its clock again.
        self.info.reopen();
        // The list of copies and the import were the window's, and went
        // with it - a question still standing as well.
        self.backups = crate::backups::Backups::default();
        self.transfer = crate::transfer::Transfer::default();
        // The header's list and what it acknowledged were the page's too.
        self.messages = super::messages::Messages::default();
        self.closing = super::closing::Closing::default();
    }

    /// The window is closing: a height of the strip still waiting to stand
    /// still is stored now.
    pub(crate) fn closing(&mut self) {
        self.strip.flush();
        if let Some(factor) = self.zoom.take_due(f64::INFINITY) {
            self.kept.push(Keep::Zoom(factor));
        }
    }

    /// A close was asked for - by the header's close button, by Windows, by
    /// the tray: says whether the
    /// window goes now. Held back while the curve editor holds a draft that
    /// is not stored; the question stands then, and what the window would
    /// store on its way out is stored all the same.
    pub(crate) fn close_requested(&mut self) -> bool {
        if self.closing.requested(&self.curve_editor.curves) {
            return true;
        }
        self.closing();
        false
    }

    /// An end of the program was asked for - "HardwareCockpit beenden" in the
    /// palette, "Beenden" in the tray's menu while the window is open: says
    /// whether it ends now. Held back as a close is while the curve editor
    /// holds a draft that is not stored; the question stands then, in the
    /// words of ending, and its answer ends the program or not
    /// (`closing.rs`, `take_quit`).
    pub(crate) fn quit_requested(&mut self) -> bool {
        self.closing.quit_requested(&self.curve_editor.curves)
    }

    /// Whether the window draws dark.
    pub(crate) fn dark(&self) -> bool {
        self.theme.dark(self.system_dark)
    }

    /// The colours of the window's ground: the theme's, or the system's
    /// while a contrast theme forces them.
    pub(crate) fn ground_palette(&self) -> Palette {
        match self.asked.contrast {
            Some(system) => look::forced(system),
            None if self.dark() => look::DARK,
            None => look::LIGHT,
        }
    }

    /// The colours the window draws in: [`Self::ground_palette`], and the
    /// page's text a step down while its readings are stale.
    pub(crate) fn palette(&self) -> Palette {
        let palette = self.ground_palette();
        // Stale: `ink` is `ink_dim`, for the page alone.
        if self.stale {
            Palette {
                ink: palette.ink_dim,
                ..palette
            }
        } else {
            palette
        }
    }

    /// Draws a theme and remembers it (`choose`): on screen at once, stored
    /// afterwards.
    pub(crate) fn choose_theme(&mut self, choice: ThemeChoice) {
        self.theme_stop = choice;
        if choice != self.theme {
            self.theme = choice;
            self.kept.push(Keep::Theme(choice));
        }
    }

    /// Folds the side bar or opens it again, and remembers the choice
    /// (`toggle`).
    pub(crate) fn toggle_fold(&mut self) {
        self.folded = !self.folded;
        self.kept.push(Keep::Folded(self.folded));
    }

    /// Speaks a language from now on, and remembers it. The next frame is
    /// drawn in the language chosen, on the page it is on. The tag follows
    /// the language as `restore` read it.
    pub(crate) fn choose_language(&mut self, language: Language) {
        let locale = *self.speech.locale();
        if language != locale.language {
            let display = display_tag(hwcockpit_platform::desktop::language::display_language());
            self.speech = Speech::new(locale.speaking(language, display));
            self.kept.push(Keep::Language(language));
        }
    }

    /// Shows temperatures in a unit from now on, and remembers it,
    /// as [`State::choose_language`] does.
    pub(crate) fn choose_unit(&mut self, unit: Unit) {
        let locale = *self.speech.locale();
        if unit != locale.unit {
            self.speech = Speech::new(locale.in_unit(unit));
            self.kept.push(Keep::Unit(unit));
        }
    }

    /// A Windows notification was pressed, leading where `press` says
    /// (ADR-0245): about the alarms, to the header's list of them - opened by
    /// the next frame that draws the header - while the list holds an alarm,
    /// where it can be understood and acknowledged; to the Events page, which
    /// says what the notification told, once it holds none, and for the lost
    /// service always (ADR-0106). The event loop opens the window, or brings it
    /// forward, round it (`app.rs`).
    ///
    /// Pressed again, it opens what it opened: an installed HardwareCockpit may hear
    /// of one press on screen twice (`notify.rs`, "Clicking one").
    pub(crate) fn notification_pressed(&mut self, press: Press, model: &Model) {
        let open = !crate::alarms::listed(model, self.messages.acknowledged()).is_empty();
        if press == Press::Alarms && open {
            self.alarms_asked = true;
        } else {
            self.go(Page::Events);
        }
    }

    /// Opens the header's list of alarms where a press asked for it, unless
    /// another dialog stands - then once it has gone (`alarms_asked`); a list
    /// that stands already is what was asked for. Called by the header as it
    /// draws, before the list.
    pub(crate) fn open_asked_alarms(&mut self) {
        if !self.alarms_asked {
            return;
        }
        if self.messages.open {
            self.alarms_asked = false;
        } else if !self.focus.covered() {
            self.alarms_asked = false;
            self.messages.open = true;
        }
    }

    /// Opens a page; says whether it changed. The address is remembered for
    /// the next start.
    pub(crate) fn go(&mut self, page: Page) -> bool {
        let changed = self.route.go(page);
        if changed {
            self.kept.push(Keep::LastPage(self.route.address()));
        }
        changed
    }

    /// Carries out what a toast's button does, the toast already gone
    /// (`toasts.act`): a profile put in force again, an export shown in its
    /// folder, a page opened.
    pub(crate) fn act(&mut self, ui: &egui::Ui, does: super::toasts::Does) {
        use super::toasts::Does;
        match does {
            Does::Activate { id, name, nothing } => {
                crate::pages::overview::profile_switch::ask(
                    &mut self.overview.band.switch,
                    &id,
                    &name,
                    nothing,
                    &mut self.requests,
                );
            }
            Does::Resume => self.handover.resume(&mut self.requests),
            Does::Reveal(path) => crate::transfer::Transfer::reveal(&path, &mut self.requests),
            Does::Go(page) => {
                if self.go(page) {
                    self.focus.land(ui, Landing::Title);
                }
            }
        }
    }

    /// One step back or forward in the history; says whether the page
    /// changed.
    pub(crate) fn step(&mut self, forward: bool) -> bool {
        let changed = if forward {
            self.route.forward()
        } else {
            self.route.back()
        };
        if changed {
            self.kept.push(Keep::LastPage(self.route.address()));
        }
        changed
    }

    /// Keeps settings for a page (`route.keep`); where it is the page on
    /// screen, its address is stored anew.
    pub(crate) fn keep(&mut self, page: Page, params: &[(&str, &str)]) {
        let before = self.route.address();
        self.route.keep(page, params);
        if self.route.address() != before {
            self.kept.push(Keep::LastPage(self.route.address()));
        }
    }

    /// Carries out what an entry of the palette does, at `now`
    /// (`entry.run`).
    pub(crate) fn run(&mut self, ui: &egui::Ui, run: Run, choosable: bool) {
        let now = ui.input(|input| input.time);
        match run {
            Run::Go(page) => {
                if self.go(page) {
                    self.focus.land(ui, Landing::Title);
                }
            }
            Run::Control(id) => {
                // Its row opened (ADR-0163): the page reads the row it opens
                // from its address.
                self.keep(Page::Control, &[("open", &id)]);
                // And brought into view once the page stands (`reveal`).
                self.control.seek(&id);
                if self.go(Page::Control) {
                    self.focus.land(ui, Landing::Title);
                }
            }
            Run::Fold => {
                if choosable {
                    self.toggle_fold();
                }
            }
            Run::ZoomIn => {
                self.zoom.step_up(now);
            }
            Run::ZoomOut => {
                self.zoom.step_down(now);
            }
            Run::ZoomReset => {
                self.zoom.reset(now);
            }
            Run::Theme(choice) => self.choose_theme(choice),
            Run::Sensor(id) => {
                // The page is asked for the row rather than the row looked
                // for from here: whether there is one
                // is the page's to know.
                if self.go(Page::Sensors) {
                    self.focus.land(ui, Landing::Title);
                }
                self.sensors.seek(&id);
            }
            Run::Resume => self.handover.resume(&mut self.requests),
            Run::Release => self.handover.release(&mut self.requests),
            Run::Stop => self.stopping.ask(crate::stopping::Question::Stop),
            // At once, or by the answer to the question over a draft not
            // stored (`quit_requested`).
            Run::Quit => self.quit = self.quit_requested(),
            Run::Setup => self.open_setup(),
            Run::Calibrate(control) => self.calibrations.show(&control),
            Run::Backups => {
                if !self.transfer.busy() {
                    self.backups.show(&mut self.requests);
                }
            }
            Run::Export => self.transfer.export(&mut self.requests),
            Run::Import => {
                let covered = self.covered();
                self.transfer.import(covered, &mut self.requests);
            }
            Run::Profile(id, name, nothing) => {
                crate::pages::overview::profile_switch::ask(
                    &mut self.overview.band.switch,
                    &id,
                    &name,
                    nothing,
                    &mut self.requests,
                );
            }
        }
    }

    /// Whether something already holds the window that the import must not
    /// open over: the setup, the calibration's dialog, or any other dialog
    /// (`covered`).
    pub(crate) fn covered(&self) -> bool {
        self.setup.open || self.calibrations.open.is_some() || self.focus.covered()
    }

    /// Opens the first-run setup at its first step (`setup.reopen`), in
    /// place of the page, which starts at its top again when it comes back.
    pub(crate) fn open_setup(&mut self) {
        self.setup.reopen();
        self.setup_page = crate::pages::setup_wizard::SetupPage::default();
        self.scroll = (None, 0.0);
    }

    /// Whether the notice of what HardwareCockpit can do to the hardware stands
    /// before the setup's first step: this account has not read the text as
    /// it is now (ADR-0286).
    pub(crate) fn notice_due(&self) -> bool {
        self.notice_read < crate::setup::NOTICE
    }

    /// "Verstanden" on the notice: read, for this window and, written to
    /// `ui.json`, for this account from now on.
    pub(crate) fn notice_understood(&mut self) {
        self.notice_read = crate::setup::NOTICE;
        self.kept.push(Keep::Notice(crate::setup::NOTICE));
    }

    /// An answer of the service to one of the pages' questions, handed to
    /// whoever asked (`requests.rs`).
    #[expect(
        clippy::too_many_lines,
        reason = "one answer after the other, handed to whoever asked"
    )]
    pub(crate) fn answered(&mut self, reply: Reply, answer: &Answer) {
        if self.inventory.answered(reply, answer) {
            return;
        }
        if matches!(reply, Reply::IdentifyStarted | Reply::IdentifyCancelled) {
            self.identifications
                .answered(reply, answer, &mut self.requests);
            return;
        }
        if crate::calibration::Calibrations::asks(reply) {
            self.calibrations
                .answered(reply, answer, &mut self.requests);
            return;
        }
        if crate::proof::Proofs::asks(reply) {
            self.proofs.answered(reply, answer, &mut self.requests);
            return;
        }
        if crate::setup::Setup::asks(reply) {
            let speech = self.speech;
            let mut desk = crate::setup::Desk {
                calibrations: &mut self.calibrations,
                identifications: &mut self.identifications,
                requests: &mut self.requests,
            };
            self.setup.answered(reply, answer, &mut desk, &*speech);
            return;
        }
        if crate::pages::control::Control::asks(reply) {
            let speech = self.speech;
            self.control.answered(
                reply,
                answer,
                &mut self.requests,
                &mut self.toasts,
                self.now,
                &*speech,
            );
            return;
        }
        if let Reply::SensorHour(number) = reply {
            self.sensors.answered(number, answer);
            return;
        }
        if let Reply::EventLines(number) = reply {
            self.events.answered(number, answer);
            return;
        }
        if let Reply::RecordingSet(level) = reply {
            let speech = self.speech;
            self.logs
                .answered(level, answer, &mut self.toasts, self.now, &*speech);
            return;
        }
        // Nothing to carry where it worked: the status says `all_full` once
        // the loop has done it, and the band reads that (`unreadable.rs`).
        // A refusal is said at once (`unreadable::refused`).
        if reply == Reply::AllFull {
            if let Err(failure) = answer {
                let speech = self.speech;
                super::unreadable::refused(failure, &mut self.toasts, self.now, &*speech);
            }
            return;
        }
        if let Reply::Handed(on) = reply {
            let speech = self.speech;
            self.handover
                .answered(on, answer, &mut self.toasts, self.now, &*speech);
            return;
        }
        if let Reply::Stopping(run) = reply {
            self.stopping.answered(run, answer);
            return;
        }
        if super::messages::Messages::asks(reply) {
            self.messages.answered(reply, answer);
            return;
        }
        if let Reply::DriverInstalled(run) = reply {
            self.installing.answered(run, answer);
            return;
        }
        if crate::backups::Backups::asks(reply) {
            let speech = self.speech;
            self.backups.answered(
                reply,
                answer,
                &mut self.requests,
                &mut self.toasts,
                self.now,
                &*speech,
            );
            return;
        }
        if crate::transfer::Transfer::asks(reply) {
            let speech = self.speech;
            self.transfer.answered(
                reply,
                answer,
                &mut self.requests,
                &mut self.toasts,
                self.now,
                &*speech,
            );
            return;
        }
        if crate::consents::Consents::asks(reply) {
            let speech = self.speech;
            self.consents.answered(
                reply,
                answer,
                &mut self.requests,
                &mut self.toasts,
                self.now,
                &*speech,
            );
            return;
        }
        if let Reply::Detailed(number) = reply {
            let speech = self.speech;
            let away = self.route.page() != Page::Settings;
            self.detailed
                .answered(number, answer, away, &mut self.toasts, self.now, &*speech);
            return;
        }
        if crate::pages::settings::Settings::asks(reply) {
            let speech = self.speech;
            self.settings.answered(
                reply,
                answer,
                &mut self.requests,
                &mut self.toasts,
                self.now,
                &speech,
            );
            return;
        }
        if crate::pages::info::Info::asks(reply) {
            self.info.answered(reply, answer);
            return;
        }
        if crate::pages::service::Service::asks(reply) {
            let speech = self.speech;
            self.service
                .answered(reply, answer, &mut self.toasts, self.now, &*speech);
            return;
        }
        if matches!(
            reply,
            Reply::CurvesStored
                | Reply::CurvesReverted
                | Reply::CurvesChecked(_)
                | Reply::CurvesReloaded
                | Reply::StandingAllowed(_)
        ) {
            let speech = self.speech;
            self.curve_editor
                .answered(reply, answer, &mut self.toasts, self.now, &*speech);
            return;
        }
        let speech = self.speech;
        self.overview.answered(
            reply,
            answer,
            &mut self.requests,
            &mut self.toasts,
            self.now,
            &*speech,
        );
    }

    /// The asks of `log.tail` the strip and the log page wrote down, for the
    /// event loop to put (`app.rs`, `ask_for_lines`).
    pub(crate) fn take_line_asks(&mut self) -> Vec<crate::logs::feed::Ask> {
        let mut asks = self.strip.take_asks();
        asks.extend(self.logs.take_asks());
        asks
    }

    /// An answer to one of them, handed to whoever holds the feed that
    /// asked.
    pub(crate) fn lines_landed(
        &mut self,
        ask: crate::logs::feed::Ask,
        answer: Option<Vec<hwcockpit_ipc::LogEntry>>,
        connected: bool,
    ) {
        match ask.holder {
            crate::logs::feed::Holder::Strip => self.strip.landed(ask, answer, connected),
            crate::logs::feed::Holder::Page => self.logs.landed(ask, answer, connected),
        }
    }

    /// Writes a choice of a page down, to be stored in `ui.json`.
    pub(crate) fn remember(&mut self, keep: Keep) {
        self.kept.push(keep);
    }

    /// A span chosen for the chart kept under `key` (ADR-0293): drawn from
    /// the next frame, and stored in `ui.json` where it changed anything.
    pub(crate) fn choose_span(&mut self, key: &str, minutes: u32) {
        if let Some(spans) = self.spans.choose(key, minutes) {
            self.remember(Keep::ChartSpans(spans));
        }
    }

    /// The questions the pages wrote down, for the event loop to put.
    pub(crate) fn take_requests(&mut self) -> Vec<crate::requests::Request> {
        self.requests.take()
    }

    /// The errands to Windows the pages wrote down, for the event loop to
    /// run (`control::Control::run`).
    pub(crate) fn take_errands(&mut self) -> Vec<(crate::requests::Errand, Reply)> {
        self.requests.take_errands()
    }

    /// Whether the program is to end, for the event loop; asked once:
    /// "HardwareCockpit beenden" run with nothing unsaved (`Run::Quit`), or the
    /// question asked before the program's end answered so that it goes
    /// (`Closing::take_ending`).
    pub(crate) fn take_quit(&mut self) -> bool {
        let ending = self.closing.take_ending();
        std::mem::take(&mut self.quit) || ending
    }

    /// Asks for Windows' window menu at `at`, in the window's points: the
    /// header's right click, Alt+Space (`header.rs`, `shell.rs`).
    pub(crate) fn ask_window_menu(&mut self, at: egui::Pos2) {
        self.window_menu = Some(at);
    }

    /// Where Windows' window menu is to be shown, for the event loop; asked
    /// once.
    pub(crate) fn take_window_menu(&mut self) -> Option<egui::Pos2> {
        self.window_menu.take()
    }

    /// What is to be stored since the last time this was asked.
    pub(crate) fn take_kept(&mut self) -> Vec<Keep> {
        if let Some(strip) = self.strip.take_due() {
            self.kept.push(Keep::LogStrip(strip));
        }
        if let Some(factor) = self.zoom.take_due(self.now) {
            self.kept.push(Keep::Zoom(factor));
        }
        std::mem::take(&mut self.kept)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What a person picked in a dialog and has not acted on yet - a
    /// calibration's speed sensor, an input to add to a mix curve - outlasts a
    /// window closed to the tray and opened again, while the rest of the two
    /// pages starts anew (ADR-0226).
    #[test]
    fn choices_not_acted_on_yet_outlast_the_tray() {
        let mut state = State::from_preferences(&Preferences::default());
        state
            .calibrations
            .pick("lpc/nct6798d/pwm/2", "found".to_owned(), "fan/2".to_owned());
        state.calibrations.open = Some("lpc/nct6798d/pwm/2".to_owned());
        // And what was begun in a proof run's dialog and on the curve editor's
        // page.
        state
            .proofs
            .pick("lpc/nct6779d/pwm/1", "fan/0".to_owned(), "fan/1".to_owned());
        state.proofs.open = Some("lpc/nct6779d/pwm/1".to_owned());
        let begun = crate::curve_picks::CurvePicks {
            new_sensor: crate::curve_picks::NewSensor {
                open: true,
                name: "Wasser".to_owned(),
                kind: 1,
                focused: true,
            },
            sensor_inputs: std::collections::BTreeMap::from([(
                "custom/mix".to_owned(),
                "cpu/0/temp/package".to_owned(),
            )]),
            mix_inputs: std::collections::BTreeMap::from([("mix".to_owned(), "cpu".to_owned())]),
            fans: crate::curve_picks::FanSheet {
                open: true,
                ticked: vec!["lpc/x/pwm/0".to_owned()],
            },
        };
        state.curve_picks = begun.clone();

        state.reopen();
        assert_eq!(
            state.proofs.picked("lpc/nct6779d/pwm/1", "fan/0"),
            Some("fan/1")
        );
        assert_eq!(state.proofs.picked("lpc/nct6779d/pwm/1", "fan/2"), None);
        assert_eq!(state.proofs.open, None, "the dialog went with the window");
        assert_eq!(state.curve_picks, begun);

        assert_eq!(
            state.calibrations.picked("lpc/nct6798d/pwm/2", "found"),
            Some("fan/2")
        );
        // Not over what has changed since.
        assert_eq!(
            state.calibrations.picked("lpc/nct6798d/pwm/2", "preset"),
            None
        );
        assert_eq!(
            state.calibrations.open, None,
            "the dialog went with the window"
        );
        assert_eq!(
            state.curve_picks.mix_inputs.get("mix").map(String::as_str),
            Some("cpu")
        );
    }

    /// What a window stores comes back as the window left it, through the
    /// file's own form.
    #[test]
    fn the_choices_survive_the_round_trip_through_ui_json() {
        let mut state = State::from_preferences(&Preferences::default());
        assert_eq!(state.route.page(), Page::Overview);
        assert_eq!(state.theme, ThemeChoice::System);
        assert!(!state.folded);

        state.choose_theme(ThemeChoice::Light);
        state.toggle_fold();
        assert!(state.go(Page::Graphics(1)));
        let mut stored = Preferences {
            processor_groups: Some("rows".to_owned()),
            ..Preferences::default()
        };
        for keep in state.take_kept() {
            keep.apply(&mut stored);
        }
        assert_eq!(state.take_kept(), Vec::new());
        let text = serde_json::to_string(&stored).expect("written");
        let read: Preferences = serde_json::from_str(&text).expect("read");
        assert_eq!(read.theme.as_deref(), Some("light"));
        assert_eq!(read.sidebar_folded, Some(true));
        assert_eq!(read.last_page.as_deref(), Some("#/hardware/gpu/1"));
        // What the frame does not own is left as it was.
        assert_eq!(read.processor_groups.as_deref(), Some("rows"));

        let again = State::from_preferences(&read);
        assert_eq!(again.theme, ThemeChoice::Light);
        assert!(again.folded);
        assert_eq!(again.route.page(), Page::Graphics(1));
    }

    /// A language and a unit chosen are spoken at once and stored in the
    /// words of `ui.json`, and come back with the next start.
    #[test]
    fn the_language_and_the_unit_are_spoken_at_once_and_stored() {
        let mut state = State::from_preferences(&Preferences {
            language: Some("de".to_owned()),
            ..Preferences::default()
        });
        assert_eq!(state.speech.overview(), "Übersicht");
        state.choose_language(Language::English);
        state.choose_unit(Unit::Fahrenheit);
        assert_eq!(state.speech.overview(), "Overview");
        assert_eq!(state.speech.nav_temperature(100.0), "212 °F");
        let kept = state.take_kept();
        assert!(kept.iter().all(Keep::speaks));
        let mut stored = Preferences::default();
        for keep in kept {
            keep.apply(&mut stored);
        }
        assert_eq!(stored.language.as_deref(), Some("en"));
        assert_eq!(stored.temperature_unit.as_deref(), Some("fahrenheit"));
        let again = State::from_preferences(&stored);
        assert_eq!(again.speech, state.speech);
        // Chosen again, nothing is stored.
        state.choose_language(Language::English);
        state.choose_unit(Unit::Fahrenheit);
        assert_eq!(state.take_kept(), Vec::new());
        assert!(!Keep::Folded(true).speaks());
    }

    /// The strip with the log is stored in the words of `ui.json`, and comes back
    /// as it was left (`log_strip`).
    #[test]
    fn the_strip_with_the_log_survives_the_round_trip_through_ui_json() {
        let mut state = State::from_preferences(&Preferences::default());
        state.strip.toggle();
        state.strip.set_following(true);
        let mut stored = Preferences::default();
        for keep in state.take_kept() {
            keep.apply(&mut stored);
        }
        let text = serde_json::to_string(&stored).expect("written");
        assert!(text.contains(r#""log_strip":{"open":true,"height":null,"follow":true}"#));
        let read: Preferences = serde_json::from_str(&text).expect("read");
        let mut again = State::from_preferences(&read);
        again.strip.measure(egui::vec2(1240.0, 760.0));
        assert!(again.strip.open(Page::Overview));
        assert!(again.strip.following());
    }

    /// The zoom is stored in the words of `ui.json` once it has stood still, and
    /// at once as the window closes (`zoom` in `preferences.rs`).
    #[test]
    fn the_zoom_survives_the_round_trip_through_ui_json() {
        let mut state = State::from_preferences(&Preferences::default());
        assert_eq!(state.zoom.percent(), 100);
        state.zoom.step_up(1.0);
        state.zoom.step_up(1.1);
        state.now = 1.2;
        assert_eq!(
            state.take_kept(),
            Vec::new(),
            "the hand is still on the wheel"
        );
        state.now = 1.4;
        let kept = state.take_kept();
        assert_eq!(kept, vec![Keep::Zoom(1.25)]);
        let mut stored = Preferences::default();
        for keep in kept {
            keep.apply(&mut stored);
        }
        let text = serde_json::to_string(&stored).expect("written");
        let read: Preferences = serde_json::from_str(&text).expect("read");
        let mut again = State::from_preferences(&read);
        assert_eq!(again.zoom.away(), Some(125));
        // Closed a moment after a step: stored all the same.
        again.zoom.reset(5.0);
        again.closing();
        assert_eq!(again.take_kept(), vec![Keep::Zoom(1.0)]);
    }

    /// A press on a notification opens the Events page where no alarm is open,
    /// whatever it was about, and the lost service's always (ADR-0106,
    /// ADR-0245): on the window that is open, and on one opened anew from the
    /// tray, and the address is the next start's. The list is not asked for.
    #[test]
    fn a_pressed_notification_leads_to_the_events_page() {
        let mut state = State::from_preferences(&Preferences {
            last_page: Some("#/hardware/cpu".to_owned()),
            ..Preferences::default()
        });
        let nothing_open = Model::default();
        assert_eq!(state.route.page(), Page::Processor);
        state.notification_pressed(Press::Alarms, &nothing_open);
        assert_eq!(state.route.page(), Page::Events);
        assert!(!state.alarms_asked);
        assert_eq!(
            state.take_kept(),
            vec![Keep::LastPage("#/events".to_owned())]
        );
        state.reopen();
        assert_eq!(state.route.page(), Page::Events);
        // Pressed again on that page: nothing to store.
        state.notification_pressed(Press::Events, &nothing_open);
        assert_eq!(state.route.page(), Page::Events);
        assert_eq!(state.take_kept(), Vec::new());
        assert!(!state.alarms_asked);
    }

    /// What the palette runs is what the frame's own controls do.
    #[test]
    fn the_palette_runs_what_the_frame_s_controls_do() {
        let ctx = egui::Context::default();
        let mut state = State::from_preferences(&Preferences::default());
        let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
            state.run(ui, Run::Theme(ThemeChoice::Dark), true);
            state.run(ui, Run::Fold, false);
            state.run(ui, Run::Control("lpc/nct6779d/pwm/1".to_owned()), true);
            state.run(ui, Run::ZoomIn, true);
        });
        output.textures_delta.clear();
        assert_eq!(state.theme, ThemeChoice::Dark);
        assert!(!state.folded, "a narrow window leaves the fold no choice");
        assert_eq!(
            state.route.address(),
            "#/rules/outputs?open=lpc/nct6779d/pwm/1"
        );
        assert_eq!(state.zoom.percent(), 110);
    }

    #[test]
    fn choosing_what_is_chosen_stores_nothing() {
        let mut state = State::from_preferences(&Preferences {
            theme: Some("dark".to_owned()),
            ..Preferences::default()
        });
        state.choose_theme(ThemeChoice::Dark);
        assert!(!state.go(Page::Overview));
        assert_eq!(state.take_kept(), Vec::new());
    }

    #[test]
    fn system_draws_what_windows_says() {
        let mut state = State {
            system_dark: true,
            ..State::default()
        };
        assert!(state.dark());
        state.choose_theme(ThemeChoice::Light);
        assert!(!state.dark());
        assert_eq!(state.palette().bg, look::LIGHT.bg);
    }
}
