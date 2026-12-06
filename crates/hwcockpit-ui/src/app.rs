// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The event loop: the tray for the life of the process, the window and its
//! renderer only while the window is open (F-053, NF-004).

use std::num::NonZeroU32;
use std::path::PathBuf;
use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use egui::{ViewportCommand, ViewportId};
use egui_wgpu::winit::Painter;
use egui_wgpu::{RendererOptions, WgpuConfiguration, WgpuSetup, WgpuSetupCreateNew, wgpu};
use egui_winit::accesskit_winit;
use egui_winit::winit::application::ApplicationHandler;
use egui_winit::winit::dpi::{LogicalSize, PhysicalPosition, PhysicalSize};
use egui_winit::winit::event::WindowEvent;
use egui_winit::winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoopProxy};
use egui_winit::winit::monitor::MonitorHandle;
use egui_winit::winit::platform::windows::{IconExtWindows, WindowAttributesExtWindows};
use egui_winit::winit::window::{Icon, Theme, Window, WindowId};
use hwcockpit_ipc::methods;
use tray_icon::menu::MenuEvent;
use tray_icon::{MouseButton, MouseButtonState, TrayIconEvent};

use crate::bridge::{Desk, FailureCode};
use crate::control::{Autostart, Control};
use crate::last_run::{self, Mishap};
use crate::logs::feed::{Ask, LINES};
use crate::look;
use crate::model::Model;
use crate::notify::{Notifier, Press};
use crate::preferences::{self, Area, Place, Preferences};
use crate::requests::{Answer, Reply};
use crate::shell;
use crate::shell::theme::ThemeChoice;
use crate::tray::{self, Choice, Closers, Shows, Tray};
use crate::words::{self, shared};

/// The window's class, by which scripts and the measurements find it.
pub(crate) const WINDOW_CLASS: &str = "HardwareCockpit";

/// The identifier of the program's icon among its resources (`ICON_ID` in
/// `build.rs`), which the window shows in the task bar and in Alt+Tab.
const ICON: u16 = 32512;

/// The program's icon, at the size Windows asks for: nothing where the
/// program carries none, as a test's binary does not.
fn program_icon() -> Option<Icon> {
    Icon::from_resource(ICON, None).ok()
}

/// The size the window opens in, in points.
const OPEN_SIZE: LogicalSize<f64> = LogicalSize::new(1240.0, 760.0);

/// The least size Windows lets the window be made, in points, width and
/// height: a half of the screen fits it at 150 % on a screen of 1920 by
/// 1080, so that Windows+Left and Windows+Right put it there (2026-11-14;
/// until then 760 by 520, which no half below 1520 points takes).
///
/// - **640 wide**: that half is 1920 / 1.5 / 2 = 640 points, and so is a
///   half at 200 % on 2560 by 1440 and at 300 % on 3840 by 2160. Nothing of
///   it goes to a frame: the window has no frame of Windows' (ADR-0127), and
///   winit 0.30 makes an undecorated window's client area the whole window
///   (`WM_NCCALCSIZE`), so the width Windows gives a snapped window is all
///   this width needs. A half narrower than the screen's - a task bar at the
///   side - does not take it.
/// - **520 high**, as before: the half is the work area's whole height,
///   672 points at 150 % on 1080 under a task bar of 48.
///
/// The frame is held at this size by the legibility sweep
/// (`testing/sweeps/legibility.rs`, "the smallest window").
pub(crate) const LEAST_SIZE: (f32, f32) = (640.0, 520.0);

/// What wakes the loop besides the window's own events.
#[derive(Debug)]
pub(crate) enum UserEvent {
    /// The bridge changed the model.
    Data,
    /// A second start asks for the window.
    Show,
    /// The command line asks to close the window (ADR-0027).
    Hide,
    /// Something happened at the tray icon.
    Icon(TrayIconEvent),
    /// An entry of the tray's menu was chosen.
    Menu(MenuEvent),
    /// What the bridge's side worked out for the tray (`watch.rs`).
    Tray(Shows),
    /// A screen reader asked something of the window.
    AccessKit(accesskit_winit::Event),
    /// What came of starting the service (`control::Control::start`).
    Started(Result<(), FailureCode>),
    /// What the service answered to an ask of the strip with the log: its
    /// lines, or nothing where the ask failed.
    Logged(Ask, Option<Vec<hwcockpit_ipc::LogEntry>>),
    /// What the service answered to a page's question (`requests.rs`).
    Answered(Reply, Answer),
    /// A Windows notification was pressed, on screen or in the notification
    /// centre, and leads here (ADR-0245; `notify.rs`).
    Pressed(Press),
    /// The graphics driver lost the device of the renderer of this number
    /// ([`watch_device`]): a new renderer takes its place where it still draws
    /// the window ([`App::swap_renderer`]).
    Lost(u64),
}

impl From<accesskit_winit::Event> for UserEvent {
    fn from(event: accesskit_winit::Event) -> Self {
        Self::AccessKit(event)
    }
}

/// The window while it is open: everything here is given up on closing.
struct Shown {
    window: Arc<Window>,
    ctx: egui::Context,
    state: egui_winit::State,
    painter: Painter,
    /// The renderer's number in this run, which its device's loss names
    /// ([`UserEvent::Lost`]).
    renderer: u64,
    /// Whether the first frame has been painted, after which the window is
    /// shown - Windows sends no paint message to a window not yet visible.
    painted: bool,
    /// When egui asked to be painted again.
    repaint_at: Option<Instant>,
    /// When the window's place is written down, a moment after it last
    /// moved or changed its size ([`Settling`]).
    settling: Settling,
    /// The place last written down while the window is open, or found as it
    /// was first shown: a place that has not changed is not written again
    /// ([`remember_settled`]).
    placed: Option<Place>,
}

/// A change to `ui.json`, made on the keeper's thread.
type Change = Box<dyn FnOnce(&mut Preferences) + Send>;

/// Writes `ui.json` off the thread that runs the window: one change at a time,
/// in the order they were made, each through `preferences::update`, which keeps
/// what it does not touch. Dropped, it lets the last of them finish before the
/// program ends.
struct Keeper {
    changes: Option<Sender<Change>>,
    thread: Option<JoinHandle<()>>,
}

impl Keeper {
    fn start() -> Self {
        let (changes, waiting) = mpsc::channel::<Change>();
        let thread = std::thread::Builder::new()
            .name("hwcockpit-ui-preferences".to_owned())
            .spawn(move || {
                for change in waiting {
                    preferences::update(change);
                }
            });
        match thread {
            Ok(thread) => Self {
                changes: Some(changes),
                thread: Some(thread),
            },
            Err(error) => {
                // Not remembered, and nothing worse: the window works as it
                // did, and the next start opens as the file last said.
                tracing::warn!(%error, "no thread for the preferences - they are not stored");
                Self {
                    changes: None,
                    thread: None,
                }
            }
        }
    }

    fn keep(&self, change: impl FnOnce(&mut Preferences) + Send + 'static) {
        if let Some(changes) = &self.changes {
            let _ = changes.send(Box::new(change));
        }
    }
}

impl Drop for Keeper {
    fn drop(&mut self) {
        self.changes = None;
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

/// The application.
pub(crate) struct App {
    model: Arc<Mutex<Model>>,
    proxy: EventLoopProxy<UserEvent>,
    open_at_start: bool,
    /// The frame's state: the page, the theme, the fold, the keyboard.
    frame: shell::State,
    /// The colours the context's own visuals were last given
    /// (`look::show`).
    drawn: look::Palette,
    /// What of the look stands fixed rather than asked of Windows: the
    /// made-up `--mock-contrast=` and `--mock-motion=`.
    fixed: look::Fixed,
    /// When Windows was last asked for its contrast theme and its
    /// animations.
    asked_at: Option<Instant>,
    keeper: Keeper,
    /// What Windows is asked for the service: Windows itself, or the
    /// made-up service's answers with `--mock`.
    control: Arc<dyn Control>,
    /// Where the window's questions to the service go (`bridge.rs`).
    desk: Desk,
    /// What shows a notification (`notify.rs`): Windows, or the made-up
    /// service's recorder with `--mock`.
    notifier: Arc<dyn Notifier>,
    tray: Option<Tray>,
    /// Who asked for the window's close requests (`tray.rs`).
    closers: Closers,
    /// Whether the hint on the first close has gone out (`close_hint_shown`
    /// in `ui.json`): read when the program starts, and set when it goes.
    hint_shown: bool,
    /// The log's folder, where a run without a renderer is recorded for the
    /// next start (`last_run.rs`); nothing where there is no log.
    log_folder: Option<PathBuf>,
    /// What the last run left to be said, said once the tray stands.
    left: Vec<Mishap>,
    /// The renderers that failed in this run, not tried again until the
    /// program starts anew (decided on 2026-11-11).
    renderers: Renderers,
    /// How many renderers this run has set up: the number of the last
    /// ([`Shown::renderer`]).
    built: u64,
    /// Whether the window talks to the made-up service (`--mock`): the
    /// tray's tooltip says so (`tray::marked`).
    made_up: bool,
    shown: Option<Shown>,
}

impl App {
    /// An application drawing from this model, with the frame as `ui.json`
    /// left it, asking `control` for the service and showing its
    /// notifications through `notifier`.
    pub(crate) fn new(
        model: Arc<Mutex<Model>>,
        proxy: EventLoopProxy<UserEvent>,
        open_at_start: bool,
        control: Arc<dyn Control>,
        desk: Desk,
        notifier: Arc<dyn Notifier>,
    ) -> Self {
        let stored = preferences::load();
        // A press on a notification wakes the loop, which opens the window
        // where it leads (ADR-0245) - whichever thread Windows reports the
        // press on.
        let pressing = proxy.clone();
        notifier.when_pressed(Arc::new(move |press| {
            let _ = pressing.send_event(UserEvent::Pressed(press));
        }));
        Self {
            model,
            proxy,
            open_at_start,
            frame: shell::State::from_preferences(&stored),
            drawn: look::DARK,
            fixed: look::Fixed::default(),
            asked_at: None,
            keeper: Keeper::start(),
            control,
            desk,
            notifier,
            tray: None,
            closers: Closers::default(),
            hint_shown: stored.close_hint_shown.unwrap_or(false),
            log_folder: None,
            left: Vec::new(),
            renderers: Renderers::default(),
            built: 0,
            made_up: false,
            shown: None,
        }
    }

    /// Records a run without a renderer in `folder`, the log's, and says
    /// what the last run left there (`left`) once the tray stands
    /// (`last_run.rs`).
    pub(crate) fn remembering(mut self, folder: Option<PathBuf>, left: Vec<Mishap>) -> Self {
        self.log_folder = folder;
        self.left = left;
        self
    }

    /// Says what the last run left - a panic, a run without a renderer -
    /// once, in a notification (`last_run::say`).
    fn say_last_run(&mut self) {
        let left = std::mem::take(&mut self.left);
        if let Some(folder) = &self.log_folder
            && !left.is_empty()
        {
            last_run::say(folder, &left, words::current().host(), &*self.notifier);
        }
    }

    /// Opens the window at `factor` in place of the zoom `ui.json` holds,
    /// as the made-up service's `--mock-zoom=` asks (`mock::zoom_from`).
    #[cfg(feature = "mock")]
    pub(crate) fn zoomed(mut self, factor: f64) -> Self {
        self.frame.zoom = shell::zoom::Zoom::from_stored(Some(factor));
        self
    }

    /// Opens the window as an account that has read the notice before the
    /// setup, or has not, in place of what `ui.json` holds, as the made-up
    /// service's `--mock-told=` asks (`mock::told_from`, ADR-0286).
    #[cfg(feature = "mock")]
    pub(crate) fn told(mut self, read: bool) -> Self {
        self.frame.notice_read = if read { crate::setup::NOTICE } else { 0 };
        self
    }

    /// Fixes the contrast theme or the animations as the made-up service's
    /// `--mock-contrast=` and `--mock-motion=` ask (`mock::look_from`).
    #[cfg(feature = "mock")]
    pub(crate) fn looking(mut self, fixed: look::Fixed) -> Self {
        self.fixed = fixed;
        self
    }

    /// Answers a press on "Jetzt suchen" from the made-up neighbourhood
    /// of `--mock-wifi=` instead of from the radio (`mock/wireless.rs`,
    /// ADR-0278): a window run with `--mock` transmits nothing.
    #[cfg(feature = "mock")]
    pub(crate) fn searching(mut self, source: hwcockpit_ui_core::wireless::Source) -> Self {
        self.frame.wireless.source = Some(source);
        self
    }

    /// Marks the tray's tooltip as the made-up service's (`tray::marked`),
    /// for a window started with `--mock`: its icon is the installed one's.
    #[cfg(feature = "mock")]
    pub(crate) fn made_up(mut self) -> Self {
        self.made_up = true;
        self
    }

    /// Asks Windows for its contrast theme and whether the window may
    /// animate (ADR-0218, "Accessibility"); a change is drawn at once.
    ///
    /// Asked as the window opens, when it gets the keyboard or Windows
    /// changes its theme, and otherwise at most once a second as frames are
    /// painted - which the readings bring every second while the window is
    /// open: Windows says of either setting only in `WM_SETTINGCHANGE`,
    /// which winit 0.30 passes on as `ThemeChanged` alone, and only where
    /// the change moves the light or dark it reports.
    fn ask_the_look(&mut self) {
        self.asked_at = Some(Instant::now());
        let asked = self.fixed.asked();
        if asked != self.frame.asked {
            self.frame.asked = asked;
            self.settle_frame();
            self.redraw();
        }
    }

    /// Runs a start of the service the frame asked for, off the window's
    /// thread - it waits for Windows' prompt and for the service - and hands
    /// the answer back as [`UserEvent::Started`] (`control::Control::start`).
    fn start_service(&self) {
        let control = Arc::clone(&self.control);
        let proxy = self.proxy.clone();
        let spawned = std::thread::Builder::new()
            .name("hwcockpit-ui-service-start".to_owned())
            .spawn(move || {
                let answer = control.start();
                let _ = proxy.send_event(UserEvent::Started(answer));
            });
        if let Err(error) = spawned {
            tracing::warn!(%error, "no thread to start the service on");
            let _ = self
                .proxy
                .send_event(UserEvent::Started(Err(FailureCode::InternalError)));
        }
    }

    /// Puts the asks of the strip with the log and of the log page to the
    /// service, each off the window's thread - an ask waits for the pipe -
    /// and hands every answer back as [`UserEvent::Logged`].
    fn ask_for_lines(&mut self) {
        for ask in self.frame.take_line_asks() {
            let desk = self.desk.clone();
            let proxy = self.proxy.clone();
            let spawned = std::thread::Builder::new()
                .name("hwcockpit-ui-log-tail".to_owned())
                .spawn(move || {
                    let answer = desk
                        .call::<methods::LogTailGet>(&hwcockpit_ipc::LogTail {
                            level: Some(ask.level.word().to_owned()),
                            limit: Some(LINES),
                        })
                        .ok()
                        .map(|answer| answer.entries);
                    let _ = proxy.send_event(UserEvent::Logged(ask, answer));
                });
            if let Err(error) = spawned {
                tracing::warn!(%error, "no thread to ask for the log's lines on");
                let _ = self.proxy.send_event(UserEvent::Logged(ask, None));
            }
        }
    }

    /// Puts the pages' questions to the service, each off the window's
    /// thread - a question waits for the pipe - and hands every answer back
    /// as [`UserEvent::Answered`] (`requests.rs`).
    fn put_requests(&mut self) {
        for request in self.frame.take_requests() {
            let desk = self.desk.clone();
            let proxy = self.proxy.clone();
            let reply = request.reply;
            let spawned = std::thread::Builder::new()
                .name("hwcockpit-ui-request".to_owned())
                .spawn(move || {
                    let answer = desk.ask(request.method, request.params);
                    let _ = proxy.send_event(UserEvent::Answered(request.reply, answer));
                });
            if let Err(error) = spawned {
                tracing::warn!(%error, "no thread to put a question to the service on");
                let _ = self.proxy.send_event(UserEvent::Answered(
                    reply,
                    Err(crate::bridge::Failure::of(FailureCode::InternalError)),
                ));
            }
        }
    }

    /// Runs the pages' errands to Windows, each off the window's thread - a
    /// change of the start type waits for Windows' prompt - and hands every
    /// answer back as [`UserEvent::Answered`] (`control::Control::run`).
    fn run_errands(&mut self) {
        for (errand, reply) in self.frame.take_errands() {
            let control = Arc::clone(&self.control);
            let proxy = self.proxy.clone();
            let spawned = std::thread::Builder::new()
                .name("hwcockpit-ui-errand".to_owned())
                .spawn(move || {
                    let answer = control.run(errand);
                    let _ = proxy.send_event(UserEvent::Answered(reply, answer));
                });
            if let Err(error) = spawned {
                tracing::warn!(%error, "no thread to run an errand to Windows on");
                let _ = self.proxy.send_event(UserEvent::Answered(
                    reply,
                    Err(crate::bridge::Failure::of(FailureCode::InternalError)),
                ));
            }
        }
    }

    /// Builds the tray icon and its menu (`tray::Tray::build`), and has its
    /// events and its menu's choices sent to the loop.
    fn make_tray(&mut self) {
        let proxy = self.proxy.clone();
        TrayIconEvent::set_event_handler(Some(move |event| {
            let _ = proxy.send_event(UserEvent::Icon(event));
        }));
        let proxy = self.proxy.clone();
        MenuEvent::set_event_handler(Some(move |event| {
            let _ = proxy.send_event(UserEvent::Menu(event));
        }));
        // In the language `ui.json` names (`words::adopt`, before this in
        // `main`), with the tick as Windows - or the made-up Windows - has
        // it, and the tooltip marked for a window against the made-up
        // service.
        match Tray::build(
            &words::current(),
            self.control.autostart().is_on(),
            self.made_up,
        ) {
            Ok(tray) => self.tray = Some(tray),
            // The window still opens; only the way back to it is missing,
            // and the log says why.
            Err(error) => tracing::warn!(%error, "no tray icon"),
        }
    }

    /// What the service answered to a page's question, or Windows to an
    /// errand (`UserEvent::Answered`).
    fn answered(&mut self, reply: Reply, answer: &Answer) {
        // The entry for starting with Windows, as the settings page read it
        // back after a change: the tray's tick follows it.
        if let (Reply::Autostart(_), Ok(value), Some(tray)) = (&reply, answer, &self.tray)
            && let Ok(state) = serde_json::from_value::<Autostart>(value.clone())
        {
            tray.set_autostart(state.is_on());
        }
        // The hour of the sensors the bridge's answer did not name goes to
        // the model, beside the hour it did name; the page only notes the
        // question landed.
        if let Reply::Extremes(number) = reply {
            let hour = answer.as_ref().ok().and_then(|value| {
                serde_json::from_value::<hwcockpit_ipc::HistoryResult>(value.clone()).ok()
            });
            if let Some(round) = self.frame.sensors.landed(number, hour.is_none())
                && let Some(hour) = hour
            {
                self.model
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .extremes
                    .topped_up(round, &hour);
            }
        } else {
            self.frame.answered(reply, answer);
        }
        self.redraw();
    }

    /// Carries out a choice in the tray's menu.
    fn choose(&mut self, event_loop: &ActiveEventLoop, choice: Choice) {
        match choice {
            Choice::Open => self.open(event_loop),
            Choice::Quit => self.quit_asked(event_loop),
            Choice::HandOver(released) => self.hand_over(released),
            Choice::Autostart(wanted) => {
                // The tick has already flipped itself. If the registry
                // refuses, it is put back rather than left lying about a
                // state the machine is not in.
                if self.control.set_autostart(wanted).is_err()
                    && let Some(tray) = &self.tray
                {
                    tray.set_autostart(!wanted);
                }
            }
            Choice::Profile(profile) => self.switch_profile(profile),
        }
    }

    /// Hands every output to the BIOS, or takes them back, from the menu
    /// (`tray::handover_method`): on a thread of its own, like a profile
    /// switch - asking waits for the bridge and the service - and what came
    /// of it said in a notification ([`tell_handed`], ADR-0244).
    fn hand_over(&self, released: bool) {
        let desk = self.desk.clone();
        let notifier = Arc::clone(&self.notifier);
        let spawned = std::thread::Builder::new()
            .name("hwcockpit-ui-handover".to_owned())
            .spawn(move || {
                let outcome = tray::call_handover(released, &desk)
                    .map(drop)
                    .map_err(|failure| failure.code);
                tell_handed(released, outcome, &*notifier);
            });
        if let Err(error) = spawned {
            tracing::error!(%error, "the hand-over could not be started");
            tell_handed(released, Err(FailureCode::InternalError), &*self.notifier);
        }
    }

    /// Puts a profile in force, from the menu: the ticks are back as the
    /// service last said them (`tray::Tray::chosen`), and the service's own
    /// word moves them once the switch has happened. On a thread of its own:
    /// asking waits for the bridge and the service.
    fn switch_profile(&self, profile: String) {
        let desk = self.desk.clone();
        let spawned = std::thread::Builder::new()
            .name("hwcockpit-ui-profile".to_owned())
            .spawn(move || {
                if let Err(failure) =
                    desk.call::<methods::ProfilesActivate>(&hwcockpit_ipc::ProfileActivate {
                        profile: profile.clone(),
                    })
                {
                    // The menu shows the profile in force either way. Without
                    // a window there is nobody to tell in words; the log
                    // keeps it.
                    tracing::warn!(
                        profile = profile.as_str(),
                        problem = %failure.code,
                        "the profile could not be switched from the tray"
                    );
                }
            });
        if let Err(error) = spawned {
            tracing::error!(%error, "the profile switch could not be started");
        }
    }

    /// "Beenden" chosen in the tray's menu: the program ends at once - but
    /// while the open window's curve editor holds a draft that is not
    /// stored. Then the window asks first, as on a close, in the words of
    /// ending, and is brought to the front for it - out of the task bar
    /// where it was minimised; its answer ends the program or not
    /// (`shell/closing.rs`, `take_quit` after the frame that answered).
    ///
    /// A window closed into the tray holds no draft to ask about: the close
    /// stored it or gave it up ([`Self::close_asked`]), and what of it the
    /// frame still keeps until the window opens again, built anew
    /// (`State::reopen`), is nobody's draft any more.
    fn quit_asked(&mut self, event_loop: &ActiveEventLoop) {
        if let Some(shown) = &self.shown
            && !self.frame.quit_requested()
        {
            shown.window.set_minimized(false);
            shown.window.focus_window();
            shown.window.request_redraw();
            return;
        }
        self.quit(event_loop);
    }

    /// Ends the program. Ending is no close to explain, whatever close
    /// request came before. The place of a window still open is written
    /// down as well.
    fn quit(&mut self, event_loop: &ActiveEventLoop) {
        let _ = self.closers.gone();
        self.close();
        event_loop.exit();
    }

    /// A close a person asked for - the frame's button, Alt+F4, the task bar -
    /// or the command line: the window goes, and the first time the hint
    /// follows. Not while the curve editor holds a draft that is not stored:
    /// then the window asks first and stays (`shell/closing.rs`), its place and
    /// the strip's height written down all the same, on every request whatever
    /// the window answered.
    fn close_asked(&mut self) {
        if self.shown.is_none() {
            return;
        }
        self.closers.requested();
        if !self.frame.close_requested() {
            self.settle_frame();
            if let Some(shown) = &self.shown {
                remember_place(&self.keeper, &shown.window);
                shown.window.request_redraw();
            }
            return;
        }
        self.close();
        self.after_close();
    }

    /// After the window has gone and the program stays.
    ///
    /// Tells the person once that HardwareCockpit keeps running here, and remembers
    /// that it did (`close_hint_shown` in `ui.json`).
    ///
    /// **Remembered once it is handed over, whatever Windows does with it.**
    /// Notifications switched off for HardwareCockpit, or do not disturb, cannot be
    /// told from a hint that was seen, and asking again on every close until
    /// one gets through would be the nagging this hint must not become.
    /// Somebody who switched notifications off has chosen not to be told
    /// things this way, and the setup's last page has said the same in the
    /// window. Only where it could not be handed over at all - this
    /// program's file was not found - is nothing stored, and the next close
    /// tries again.
    ///
    /// **Not behind the two switches of ADR-0106.** They name their
    /// occasions, an emergency and a lost service, and a hint that comes
    /// once per user is neither (`notify.rs`, "And one hint, once").
    fn after_close(&mut self) {
        if hint_once(self.closers.gone(), self.hint_shown, &*self.notifier) {
            self.hint_shown = true;
            self.keeper
                .keep(|preferences| preferences.close_hint_shown = Some(true));
        }
    }

    fn open(&mut self, event_loop: &ActiveEventLoop) {
        if let Some(shown) = &self.shown {
            shown.window.set_minimized(false);
            shown.window.focus_window();
            return;
        }
        // No renderer drew it in this run: said, not tried again.
        if undrawable(&self.renderers, &*self.notifier) {
            return;
        }
        let attributes = Window::default_attributes()
            .with_title(shared::BRAND)
            .with_inner_size(OPEN_SIZE)
            .with_min_inner_size(LogicalSize::new(
                f64::from(LEAST_SIZE.0),
                f64::from(LEAST_SIZE.1),
            ))
            .with_visible(false)
            // No title bar of Windows' (ADR-0127): the header is the title
            // bar and carries the three buttons (`shell/header.rs`). The
            // shadow keeps the frame's edge and, on Windows 11, its rounded
            // corners.
            .with_decorations(false)
            .with_undecorated_shadow(true)
            .with_window_icon(program_icon())
            .with_taskbar_icon(program_icon())
            .with_class_name(WINDOW_CLASS);
        // Where it was last closed, if that place still exists on this
        // desktop (`preferences::is_reachable`).
        let monitors: Vec<Area> = event_loop
            .available_monitors()
            .map(|monitor| area_of(&monitor))
            .collect();
        let remembered = preferences::load()
            .window
            .filter(|place| preferences::is_reachable(place, &monitors));
        let window = match event_loop.create_window(attributes) {
            Ok(window) => Arc::new(window),
            Err(error) => {
                tracing::error!(%error, "no window");
                return;
            }
        };
        if let Some(place) = remembered {
            settle(&window, place);
        }

        // A window opened from the tray is a new one: its history and its
        // keyboard start again, on the page it was closed on.
        self.frame.reopen();
        // What Windows is in, which "System" follows, and the window's own
        // edge in the theme chosen (`frame_theme`).
        self.frame.system_dark = window.theme() == Some(Theme::Dark);
        window.set_theme(frame_theme(self.frame.theme));
        self.asked_at = Some(Instant::now());
        self.frame.asked = self.fixed.asked();
        let ctx = egui::Context::default();
        self.drawn = self.frame.ground_palette();
        look::apply(&ctx, self.drawn.is_dark());
        look::show(&ctx, &self.drawn);
        // At the zoom it was left at, before the window is shown.
        ctx.set_zoom_factor(self.frame.zoom.factor());

        // Without a renderer the window built unseen goes again. The renderers
        // that failed are not tried again in this run; where none is left, it
        // is said at once, as every later press on the tray says it
        // (`undrawable`), and the next start says it too (`last_run.rs`).
        let Some(painter) = painter_for(&ctx, &window, &mut self.renderers) else {
            undrawn(&self.renderers, self.log_folder.as_deref(), &*self.notifier);
            return;
        };
        // Its errors said in the log rather than ending the program, and the
        // loss of its device waking the loop.
        self.built = self.built.wrapping_add(1);
        if let Some(render) = painter.render_state() {
            let proxy = self.proxy.clone();
            watch_device(&render.device, self.built, move |event| {
                let _ = proxy.send_event(event);
            });
        }
        // The file dialogs stand over this window while it is open - only
        // once it will be, and not over the handle of one that went again
        // for want of a renderer.
        self.control.own(handle_of(&window));

        #[expect(
            clippy::cast_possible_truncation,
            reason = "a scale factor fits an f32"
        )]
        let scale = window.scale_factor() as f32;
        let mut state = egui_winit::State::new(
            ctx.clone(),
            ViewportId::ROOT,
            event_loop,
            Some(scale),
            window.theme(),
            painter.max_texture_side(),
        );
        // Before the window is shown, as AccessKit requires.
        state.init_accesskit(event_loop, &window, self.proxy.clone());

        self.shown = Some(Shown {
            window,
            ctx,
            state,
            painter,
            renderer: self.built,
            painted: false,
            repaint_at: None,
            settling: Settling::default(),
            placed: None,
        });
        // Painted here and not on a redraw request: Windows sends no paint
        // message to a window that is not visible yet.
        self.paint();
    }

    /// Closes the window into the tray: its place written down first, while
    /// there is a window to ask (`remember_place`), then the window, its
    /// context and the renderer given up (NF-004).
    fn close(&mut self) {
        // A height of the strip dragged a moment before is stored as
        // dragged.
        self.frame.closing();
        self.settle_frame();
        if let Some(shown) = self.shown.take() {
            remember_place(&self.keeper, &shown.window);
            self.control.own(None);
        }
    }

    /// Puts a new renderer in place of one whose device the graphics driver
    /// lost, for the same window (decided on 2026-11-14).
    ///
    /// The window, its context and the frame stay: the page, a curve draft
    /// not stored, an open dialog, what each page keeps, the start screen
    /// shown once, a window minimised or maximised and where it stands. Until
    /// then the window was closed and opened again as from the tray, and all
    /// of that went with it - a minimised window came up as well.
    ///
    /// The lost painter is given up first: its surface holds the window, and
    /// the new one makes a surface of its own for it (`Painter::set_window`
    /// in egui-wgpu 0.38, `src/winit.rs`). The new one is found as at opening
    /// ([`painter_for`]): the attempts that failed in this run are left out
    /// (`Renderers`), and the lost one has not failed, so it is tried again
    /// first. Where none draws the window any more, it goes as one that
    /// opens without a renderer does - said at once, recorded for the next
    /// start ([`undrawn`]) - its place written down first.
    ///
    /// The context's textures are sent to the new painter again
    /// ([`send_textures_again`]): it knows none of them.
    fn swap_renderer(&mut self) {
        let Some(shown) = self.shown.take() else {
            return;
        };
        let Shown {
            window,
            ctx,
            mut state,
            painter,
            renderer: _,
            painted,
            repaint_at,
            settling,
            placed,
        } = shown;
        drop(painter);
        let Some(painter) = painter_for(&ctx, &window, &mut self.renderers) else {
            // As `close` gives a window up, without the hint on closing:
            // nobody closed it.
            self.frame.closing();
            self.settle_frame();
            remember_place(&self.keeper, &window);
            self.control.own(None);
            undrawn(&self.renderers, self.log_folder.as_deref(), &*self.notifier);
            return;
        };
        self.built = self.built.wrapping_add(1);
        if let Some(render) = painter.render_state() {
            let proxy = self.proxy.clone();
            watch_device(&render.device, self.built, move |event| {
                let _ = proxy.send_event(event);
            });
        }
        // Another backend may take larger or smaller textures; egui lays the
        // font atlas out anew for a changed side by itself.
        if let Some(side) = painter.max_texture_side() {
            state.set_max_texture_side(side);
        }
        // Before the first paint nothing was sent yet: what the context
        // holds is still waiting in its delta, for whichever painter comes.
        if painted {
            send_textures_again(&ctx);
        }
        self.shown = Some(Shown {
            window,
            ctx,
            state,
            painter,
            renderer: self.built,
            painted,
            repaint_at,
            settling,
            placed,
        });
        if painted {
            // Not while minimised (`redraw`): the window stays down until
            // somebody brings it up, and is drawn then.
            self.redraw();
        } else {
            // Windows sends no paint message to a window not yet visible,
            // as at opening.
            self.paint();
        }
    }

    /// Stores what the frame changed, and draws a changed theme everywhere
    /// at once - the window's edge as well. A changed language or unit is
    /// the tray's and the notifications' as well from then on
    /// (`words::speak`), and the tray's entries are named anew.
    fn settle_frame(&mut self) {
        if self.frame.starting.take_wanted() {
            self.start_service();
        }
        self.ask_for_lines();
        self.put_requests();
        self.run_errands();
        for keep in self.frame.take_kept() {
            if let shell::state::Keep::Theme(choice) = &keep
                && let Some(shown) = &self.shown
            {
                shown.window.set_theme(frame_theme(*choice));
            }
            if keep.speaks() {
                words::speak(self.frame.speech);
                if let Some(tray) = &self.tray {
                    tray.retitle(&self.frame.speech);
                }
                // The sensors the board's table and the notebook's firmware
                // name, in the language now spoken (`wiring.rs`).
                self.model
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .name_sensors(&*self.frame.speech);
            }
            self.keeper.keep(move |preferences| keep.apply(preferences));
        }
        let ground = self.frame.ground_palette();
        if ground != self.drawn
            && let Some(shown) = &self.shown
        {
            self.drawn = ground;
            look::show(&shown.ctx, &ground);
            shown.window.request_redraw();
        }
    }

    fn paint(&mut self) {
        if self
            .asked_at
            .is_none_or(|asked| asked.elapsed() >= Duration::from_secs(1))
        {
            self.ask_the_look();
        }
        let palette = self.frame.palette();
        let Some(shown) = &mut self.shown else {
            return;
        };
        // The zoom the frame chose, before the frame is laid out at it: egui
        // takes a new factor at the start of the pass.
        if (shown.ctx.zoom_factor() - self.frame.zoom.factor()).abs() > f32::EPSILON {
            shown.ctx.set_zoom_factor(self.frame.zoom.factor());
        }
        let raw = shown.state.take_egui_input(&shown.window);
        look::hold_still(&shown.ctx, self.frame.asked.still);
        let window = shell::Window {
            maximised: shown.window.is_maximized(),
            overhang: overhang(&shown.window, self.frame.zoom.factor()),
            hidden: shown.window.is_minimized() == Some(true),
        };
        let frame = &mut self.frame;
        let mut full = {
            let model = self.model.lock().unwrap_or_else(PoisonError::into_inner);
            shown
                .ctx
                .run_ui(raw, |ui| content(ui, &model, frame, window))
        };
        // The screen reader's focus on the page's heading or `main` where
        // the frame landed it there.
        shell::access::steer(&shown.ctx, &mut full.platform_output);
        shown
            .state
            .handle_platform_output(&shown.window, std::mem::take(&mut full.platform_output));
        let primitives = shown.ctx.tessellate(full.shapes, full.pixels_per_point);
        shown.painter.paint_and_update_textures(
            ViewportId::ROOT,
            full.pixels_per_point,
            egui::Rgba::from(palette.bg).to_array(),
            &primitives,
            &mut full.textures_delta,
            Vec::new(),
            &shown.window,
        );
        // The first picture stands - the start screen (ADR-0156) - and the
        // window built unseen may be seen, at the end of the first paint
        // itself.
        if !shown.painted {
            shown.painted = true;
            shown.window.set_visible(true);
            // Where it stands now is where it was put (`settle`): the moves
            // and sizes Windows reports for that are not written again.
            shown.placed = standing_of(&shown.window).map(|(place, _)| place);
        }
        let (delay, commands) = full
            .viewport_output
            .remove(&ViewportId::ROOT)
            .map_or((Duration::MAX, Vec::new()), |output| {
                (output.repaint_delay, output.commands)
            });
        if delay.is_zero() {
            shown.window.request_redraw();
            shown.repaint_at = None;
        } else {
            shown.repaint_at = Instant::now().checked_add(delay);
        }

        // What the frame asked of the window: resized, minimised, maximised
        // by egui-winit, as egui's own integrations do it; moved and closed
        // here. Closing puts the window into the tray (NF-004). Moving is
        // asked of Windows at once: egui-winit asks only a window that has
        // the keyboard, against a trouble of X11's, and a press on the title
        // bar of a window in the background is the press that brings it
        // forward - the drag of that press was lost on 2026-10-30.
        let (close, rest): (Vec<_>, Vec<_>) = commands
            .into_iter()
            .partition(|command| matches!(command, ViewportCommand::Close));
        let (drag, rest): (Vec<_>, Vec<_>) = rest
            .into_iter()
            .partition(|command| matches!(command, ViewportCommand::StartDrag));
        if !drag.is_empty()
            && let Err(error) = shown.window.drag_window()
        {
            tracing::warn!(%error, "the window could not be moved");
        }
        if let Some(at) = self.frame.take_window_menu() {
            window_menu(shown, at);
        }
        if !rest.is_empty() {
            // Drawn again at once, at the size the command gave it.
            shown.window.request_redraw();
            let mut info = egui::ViewportInfo::default();
            egui_winit::process_viewport_commands(
                &shown.ctx,
                &mut info,
                rest,
                &shown.window,
                &mut Vec::new(),
            );
        }
        let close = !close.is_empty();
        self.settle_frame();
        // A zoom chosen in this frame is drawn in the next.
        if let Some(shown) = &self.shown
            && (shown.ctx.zoom_factor() - self.frame.zoom.factor()).abs() > f32::EPSILON
        {
            shown.window.request_redraw();
        }
        // "Ohne Speichern schließen", or the store of "Übernehmen und
        // schließen" gone through: the window goes without being asked
        // again, as `destroy` was no second close request. Where the
        // question stood before the program's end, its answer is
        // `take_quit`'s, after this frame (`window_event`).
        if self.frame.closing.take_going() {
            self.close();
            self.after_close();
        } else if close {
            self.close_asked();
        }
    }

    /// Asks for the window to be drawn again - not while it is minimised
    /// ([`on_screen`]).
    fn redraw(&self) {
        if let Some(shown) = &self.shown
            && on_screen(shown.window.is_minimized())
        {
            shown.window.request_redraw();
        }
    }
}

/// Shows Windows' window menu where the frame asked for it - a right click
/// on the header, Alt+Space (`State::take_window_menu`) -: at that point of
/// the window, its points turned into its pixels. Windows answers a choice
/// with the command a frame of its own would have sent - move, size,
/// minimise, maximise, close (`show_window_menu` in winit 0.30, which posts
/// it as `WM_SYSCOMMAND`) -, and the window is drawn again once the menu is
/// gone.
fn window_menu(shown: &Shown, at: egui::Pos2) {
    let pixels = f64::from(shown.ctx.pixels_per_point());
    shown.window.show_window_menu(PhysicalPosition::new(
        f64::from(at.x) * pixels,
        f64::from(at.y) * pixels,
    ));
    shown.window.request_redraw();
}

/// Whether a window Windows reports as `minimised` is drawn at all (NF-004):
/// not while it is minimised.
///
/// Until 2026-11-11 every frame of the service's drew it all the same, and
/// whatever egui asked to be drawn again on a clock. The model is kept as
/// the bridge changes it either way, and the frame takes what is owed when
/// it is drawn again: restoring the window resizes it and Windows asks for
/// it to be painted, both of which draw it at once (`window_event`). A
/// window behind others is drawn as before: winit 0.30 reports no
/// `Occluded` on Windows (`WindowEvent::Occluded`, "Windows: Unsupported").
fn on_screen(minimised: Option<bool>) -> bool {
    minimised != Some(true)
}

/// What the loop does before it waits again (`about_to_wait`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Wake {
    /// Draw now, and wait for whatever comes.
    Now,
    /// Wait until then, when egui asked to be drawn again.
    At(Instant),
    /// Wait for whatever comes.
    Idle,
}

/// [`Wake`] for a window egui asked to draw again at `repaint_at`, at
/// `now`: nothing on a clock while it is not on screen ([`on_screen`]).
fn wake(repaint_at: Option<Instant>, now: Instant, on_screen: bool) -> Wake {
    match repaint_at {
        _ if !on_screen => Wake::Idle,
        Some(at) if at <= now => Wake::Now,
        Some(at) => Wake::At(at),
        None => Wake::Idle,
    }
}

/// Tells the person once that the program keeps running in the tray, after
/// a close `closer` asked for, where the hint has not gone out yet
/// (`hint_shown`): says whether it went out now, which is then to be
/// remembered (`App::after_close`).
fn hint_once(closer: Option<tray::Closer>, hint_shown: bool, notifier: &dyn Notifier) -> bool {
    if !tray::hint_due(closer, hint_shown) {
        return false;
    }
    let host = words::current().host();
    match notifier.hint(host.close_hint_title, host.close_hint_body) {
        Ok(()) => {
            tracing::info!("told once that the program keeps running in the tray");
            true
        }
        Err(problem) => {
            tracing::warn!(%problem, "the hint on closing could not be shown");
            false
        }
    }
}

/// Says what came of a hand-over the tray's menu asked for (ADR-0244): the
/// receipt of every output handed to the BIOS, or taken back, or that it did
/// not come about and why (`tray::handed_notice`), in a notification, and in
/// the log with the failure's code.
///
/// **Not behind the two switches of ADR-0106.** They name their occasions,
/// an emergency and a lost service; this answers a press somebody made a
/// moment ago, where that press was made - as the window's receipt answers a
/// press in the window. Windows' own settings apply to it as to every other.
/// A hint, as the one on the first close: a press on it does nothing
/// (`Notifier::hint`).
fn tell_handed(released: bool, outcome: Result<(), FailureCode>, notifier: &dyn Notifier) {
    match outcome {
        Ok(()) => tracing::info!(released, "asked from the tray"),
        Err(code) => tracing::warn!(
            released,
            problem = %code,
            "the hand-over could not be asked for from the tray"
        ),
    }
    let (title, body) = tray::handed_notice(released, outcome, words::current().host());
    if let Err(problem) = notifier.hint(title, body) {
        tracing::warn!(%problem, "what came of the hand-over could not be said");
    }
}

impl ApplicationHandler<UserEvent> for App {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.tray.is_none() {
            self.make_tray();
            self.say_last_run();
            if self.open_at_start {
                self.open(event_loop);
            }
        }
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, _id: WindowId, event: WindowEvent) {
        let Some(shown) = &mut self.shown else {
            return;
        };
        let response = shown.state.on_window_event(&shown.window, &event);
        // egui-winit says "repaint" for the paint request itself too; asking
        // for another one then paints without end.
        // Whether to paint again is decided after painting, from the delay
        // egui asks for.
        if response.repaint && !matches!(event, WindowEvent::RedrawRequested) {
            shown.window.request_redraw();
        }
        match event {
            WindowEvent::CloseRequested => {
                // Into the tray: the window, its context and the renderer with
                // its device go, the process and the tray stay (NF-004).
                self.close_asked();
                event_loop.set_control_flow(ControlFlow::Wait);
            }
            WindowEvent::ThemeChanged(theme) => {
                // Windows changed its light or dark: "System" follows it at
                // once. Windows' change also set the window's edge to its own
                // theme again (`WM_SETTINGCHANGE` in winit 0.30), so the
                // choice is put back on it.
                self.frame.system_dark = theme == Theme::Dark;
                shown.window.set_theme(frame_theme(self.frame.theme));
                shown.window.request_redraw();
                self.settle_frame();
                // A contrast theme switched on or off moves what winit
                // reports as Windows' light or dark (it reports light while
                // one is on), and comes here.
                self.ask_the_look();
            }
            WindowEvent::Focused(true) => self.ask_the_look(),
            WindowEvent::Resized(size) => {
                if let (Some(width), Some(height)) =
                    (NonZeroU32::new(size.width), NonZeroU32::new(size.height))
                {
                    shown
                        .painter
                        .on_window_resized(ViewportId::ROOT, width, height);
                }
                shown.window.request_redraw();
                // Its place written down once it stands still
                // (`about_to_wait`).
                shown.settling.moved(Instant::now());
            }
            WindowEvent::Moved(_) => shown.settling.moved(Instant::now()),
            // Not while minimised (`on_screen`): whatever asked for it, the
            // window's showing again draws it. The palette's "HardwareCockpit
            // beenden" ends the program after the frame that ran it, as the
            // tray's "Beenden" does, and so does an answer to the question
            // over a draft that lets the program end (`take_quit`): the
            // frame asked first, where it had to.
            WindowEvent::RedrawRequested if on_screen(shown.window.is_minimized()) => {
                self.paint();
                if self.frame.take_quit() {
                    self.quit(event_loop);
                }
            }
            _ => {}
        }
    }

    fn user_event(&mut self, event_loop: &ActiveEventLoop, event: UserEvent) {
        match event {
            UserEvent::Data => self.redraw(),
            UserEvent::Show
            | UserEvent::Icon(TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            }) => self.open(event_loop),
            UserEvent::Hide => {
                // Closed, not hidden: the same as the person closing it, so
                // its place is remembered and its renderer goes. Said to be
                // the command line's beforehand, so the close brings no hint:
                // whoever types the command knows where the program is
                // (`Closers::command`). Over an unsaved curve draft it asks
                // first, as any close does.
                if self.shown.is_some() {
                    self.closers.command();
                    self.close_asked();
                }
            }
            UserEvent::Started(answer) => {
                let connected = self
                    .model
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .connected;
                self.frame
                    .starting
                    .answered(answer, connected, Instant::now());
                self.redraw();
            }
            UserEvent::Logged(ask, answer) => {
                let connected = self
                    .model
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .connected;
                self.frame.lines_landed(ask, answer, connected);
                self.redraw();
            }
            UserEvent::Answered(reply, answer) => self.answered(reply, &answer),
            UserEvent::Pressed(press) => {
                // The window opens where the press leads, or turns there where
                // it is open (ADR-0245): the header's list of alarms while one
                // is open, else the Events page. Chosen first, so that a window
                // opened anew comes up there - the page is kept by
                // `State::reopen`, the list's opening waits for the first frame
                // that draws the header.
                {
                    let model = self.model.lock().unwrap_or_else(PoisonError::into_inner);
                    self.frame.notification_pressed(press, &model);
                }
                self.settle_frame();
                self.open(event_loop);
                self.redraw();
            }
            UserEvent::Lost(renderer) => {
                // Only the renderer goes: the window, its context and the
                // frame stay as they are (`swap_renderer`). Not for a
                // renderer that has gone already.
                if swaps(self.shown.as_ref().map(|shown| shown.renderer), renderer) {
                    self.swap_renderer();
                }
            }
            UserEvent::Icon(_) => {}
            UserEvent::Menu(event) => {
                if let Some(choice) = self.tray.as_ref().and_then(|tray| tray.chosen(&event)) {
                    self.choose(event_loop, choice);
                }
            }
            UserEvent::Tray(shows) => {
                if let Some(tray) = &mut self.tray {
                    tray.show(shows);
                }
            }
            UserEvent::AccessKit(event) => {
                let Some(shown) = &mut self.shown else {
                    return;
                };
                match event.window_event {
                    accesskit_winit::WindowEvent::InitialTreeRequested => {
                        shown.ctx.enable_accesskit();
                    }
                    accesskit_winit::WindowEvent::ActionRequested(request) => {
                        // A button that opens something says whether it is
                        // open, and UI Automation offers
                        // it as expanding and collapsing rather than as
                        // pressing; egui takes only a press, which is what
                        // opens and closes it here.
                        let mut request = request;
                        if matches!(
                            request.action,
                            egui::accesskit::Action::Expand | egui::accesskit::Action::Collapse
                        ) {
                            request.action = egui::accesskit::Action::Click;
                        }
                        shown.state.on_accesskit_action_request(request);
                    }
                    accesskit_winit::WindowEvent::AccessibilityDeactivated => {
                        shown.ctx.disable_accesskit();
                    }
                }
                shown.window.request_redraw();
            }
        }
    }

    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        let Some(shown) = &mut self.shown else {
            event_loop.set_control_flow(ControlFlow::Wait);
            return;
        };
        let now = Instant::now();
        // The place of a window that has stood still a moment since it last
        // moved, written on the keeper's thread.
        if shown.settling.take_due(now) {
            remember_settled(&self.keeper, shown);
        }
        let repaint = match wake(
            shown.repaint_at,
            now,
            on_screen(shown.window.is_minimized()),
        ) {
            Wake::Now => {
                shown.repaint_at = None;
                shown.window.request_redraw();
                None
            }
            Wake::At(at) => Some(at),
            Wake::Idle => None,
        };
        // Woken for whichever comes first: the repaint egui asked for, or
        // the moment the place is due.
        let until = repaint.into_iter().chain(shown.settling.due_at()).min();
        event_loop.set_control_flow(until.map_or(ControlFlow::Wait, ControlFlow::WaitUntil));
    }
}

/// One way of drawing the window, in the order [`painter_for`] tries them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Attempt {
    /// wgpu on OpenGL (ADR-0218, "How it is built"); `WGPU_BACKEND` still
    /// overrides it, for measuring.
    OpenGl,
    /// wgpu's own choice, where no OpenGL adapter is found.
    Default,
    /// Direct3D 12's rasteriser on the processor, WARP, which every Windows 10
    /// and 11 has: the window drawn more slowly rather than not at all, where a
    /// graphics driver refuses both of the others. Not offered by egui-wgpu as
    /// a switch, so picked from the adapters wgpu lists ([`is_software`]).
    Warp,
}

/// The attempts, in order.
const ATTEMPTS: [Attempt; 3] = [Attempt::OpenGl, Attempt::Default, Attempt::Warp];

/// What this run learnt of the renderers: the attempts that failed, which
/// are not tried again until the program starts anew (decided on
/// 2026-11-11). Each costs a wait for the driver on the window's thread, and
/// one that refused a moment ago refuses again: a graphics driver does not
/// mend itself between two presses on the tray.
#[derive(Debug, Default)]
struct Renderers {
    failed: Vec<(Attempt, String)>,
}

impl Renderers {
    /// The attempts still to be tried, in order.
    fn left(&self) -> impl Iterator<Item = Attempt> + '_ {
        ATTEMPTS
            .into_iter()
            .filter(|attempt| !self.failed.iter().any(|(failed, _)| failed == attempt))
    }

    /// Whether every attempt failed: the window cannot be drawn in this run.
    fn exhausted(&self) -> bool {
        self.left().next().is_none()
    }
}

/// Whether the window cannot be drawn in this run, which is then said in a
/// notification in place of a window (decided on 2026-11-11): a press on the
/// tray that did nothing would look like a program that hangs. A hint, like
/// the one on the first close: nothing to press.
fn undrawable(renderers: &Renderers, notifier: &dyn Notifier) -> bool {
    if !renderers.exhausted() {
        return false;
    }
    let host = words::current().host();
    if let Err(problem) = notifier.hint(host.undrawable_title, host.undrawable_body) {
        tracing::warn!(%problem, "that the window cannot be drawn could not be said");
    }
    true
}

/// A window whose renderers have all failed as it opened: recorded in the
/// log's folder `folder` for the next start (`last_run.rs`), and said at
/// once in the notification every later press on the tray says
/// ([`undrawable`]) - the press that opened it would otherwise have shown
/// nothing at all.
fn undrawn(renderers: &Renderers, folder: Option<&std::path::Path>, notifier: &dyn Notifier) {
    if let Some(folder) = folder {
        last_run::record(folder, Mishap::Undrawn);
    }
    let _ = undrawable(renderers, notifier);
}

impl Attempt {
    /// The configuration wgpu is set up with for it.
    fn configuration(self) -> WgpuConfiguration {
        let mut setup = WgpuSetupCreateNew::without_display_handle();
        match self {
            Self::OpenGl => {
                setup.instance_descriptor.backends =
                    wgpu::Backends::from_env().unwrap_or(wgpu::Backends::GL);
            }
            Self::Default => return WgpuConfiguration::default(),
            Self::Warp => {
                setup.instance_descriptor.backends = wgpu::Backends::DX12;
                setup.native_adapter_selector = Some(Arc::new(
                    |adapters: &[wgpu::Adapter], surface: Option<&wgpu::Surface<'_>>| {
                        adapters
                            .iter()
                            .filter(|adapter| {
                                surface.is_none_or(|on| adapter.is_surface_supported(on))
                            })
                            .find(|adapter| is_software(&adapter.get_info()))
                            .cloned()
                            .ok_or_else(|| "Direct3D 12 lists no software adapter".to_owned())
                    },
                ));
            }
        }
        WgpuConfiguration {
            wgpu_setup: WgpuSetup::CreateNew(setup),
            ..WgpuConfiguration::default()
        }
    }
}

/// Whether an adapter is WARP: Direct3D 12's, and drawing on the processor
/// (`DXGI_ADAPTER_FLAG_SOFTWARE`, which wgpu-hal 30 reports as
/// `DeviceType::Cpu` in `src/dx12/adapter.rs`).
fn is_software(info: &wgpu::AdapterInfo) -> bool {
    info.backend == wgpu::Backend::Dx12 && info.device_type == wgpu::DeviceType::Cpu
}

/// The renderer for a window: each of [`ATTEMPTS`] that has not failed in this
/// run in turn, and the first that draws taken; each that fails is kept in
/// `renderers`. What failed before it is said with the warning that the window
/// is drawn by the processor, or with the error that it cannot be drawn at all;
/// a failure of OpenGL alone, after which wgpu's own choice draws, only at
/// `info`.
fn painter_for(
    ctx: &egui::Context,
    window: &Arc<Window>,
    renderers: &mut Renderers,
) -> Option<Painter> {
    let attempts: Vec<Attempt> = renderers.left().collect();
    for attempt in attempts {
        let mut painter = pollster::block_on(Painter::new(
            ctx.clone(),
            attempt.configuration(),
            false,
            RendererOptions::default(),
        ));
        match pollster::block_on(painter.set_window(ViewportId::ROOT, Some(Arc::clone(window)))) {
            Ok(()) => {
                if let Some(render) = painter.render_state() {
                    let info = render.adapter.get_info();
                    if attempt == Attempt::Warp {
                        tracing::warn!(
                            adapter = %info.name,
                            failed = ?renderers.failed,
                            "no graphics driver draws the window - it is drawn by the processor"
                        );
                    }
                    tracing::info!(
                        ?attempt,
                        backend = ?info.backend,
                        adapter = %info.name,
                        driver = %info.driver_info,
                        "renderer"
                    );
                }
                return Some(painter);
            }
            Err(error) => {
                tracing::info!(?attempt, %error, "the renderer could not be set up");
                renderers.failed.push((attempt, error.to_string()));
            }
        }
    }
    tracing::error!(
        failed = ?renderers.failed,
        "no renderer for the window, not even on the processor - the window cannot be shown until the program starts anew"
    );
    None
}

/// Watches the device of a renderer.
///
/// - **An error nobody catches is said in the log**, and the window carries
///   on. wgpu ends the process in a panic over one by default
///   (`default_error_handler` in wgpu 30's `src/backend/wgpu_core.rs`), and
///   egui-wgpu 0.38 sets nothing of its own: a validation error, an internal
///   one or a want of memory took the window with it, and the tray and the
///   notifications of an emergency (ADR-0106) with the window.
/// - **A device the graphics driver lost** - a reset after the graphics card
///   stopped answering, a driver installed meanwhile - drew nothing more, the
///   last picture standing. Its loss hands `wake` [`UserEvent::Lost`] with
///   the renderer's number, `renderer`, and a new renderer takes its place
///   for the same window ([`swaps`], [`App::swap_renderer`]). wgpu reports a
///   loss once and does not route it through the error handler as well.
///
/// Set once the renderer stands: what goes wrong while egui-wgpu sets it up
/// still ends the program, as there is no device to set anything on before.
fn watch_device(device: &wgpu::Device, renderer: u64, wake: impl Fn(UserEvent) + Send + 'static) {
    // The first error of a renderer at `error`, the rest at `debug`: one
    // that comes back with every frame would otherwise write a line per
    // frame, sixty a second - the service says a repeated fault the same
    // way (`Faults` in `crates/hwcockpitd/src/logging.rs`).
    let said = std::sync::atomic::AtomicBool::new(false);
    device.on_uncaptured_error(Arc::new(move |error: wgpu::Error| {
        if said.swap(true, std::sync::atomic::Ordering::Relaxed) {
            tracing::debug!(%error, "the renderer reported another error");
        } else {
            tracing::error!(
                %error,
                "the renderer reported an error - the window carries on; further ones go to the debug level"
            );
        }
    }));
    device.set_device_lost_callback(move |reason, message| {
        tracing::warn!(
            ?reason,
            %message,
            renderer,
            "the graphics driver lost the window's renderer - a new one takes its place"
        );
        wake(UserEvent::Lost(renderer));
    });
}

/// Whether the loss of the renderer numbered `lost` puts a new one in its
/// place ([`App::swap_renderer`]): where it is the renderer drawing the
/// window, `shown`. Not where the window has gone since, or is drawn by
/// another by now - the loss may be told after the window it drew went, or
/// after its place was taken.
fn swaps(shown: Option<u64>, lost: u64) -> bool {
    shown == Some(lost)
}

/// Sends a context's textures to a new painter, which knows none of them
/// ([`App::swap_renderer`]).
///
/// egui keeps its textures in the context and hands a painter only what
/// changed since the last frame (`TextureManager::take_delta` in epaint
/// 0.38, `src/textures.rs`); a new painter would draw the next frame without
/// the font atlas and the icons, and the next glyph added to the atlas - a
/// part of a texture it never had - would end the program in egui-wgpu's
/// panic, "Tried to update a texture that has not been allocated yet"
/// (`Renderer::update_texture` in egui-wgpu 0.38, `src/renderer.rs`).
///
/// - **The font atlas** is sent whole, as egui sends it after laying it out
///   anew (`TextureAtlas::take_delta` in epaint 0.38,
///   `src/texture_atlas.rs`): its image as the context holds it, under its
///   identifier, with the atlas's own options.
/// - **The textures of the image loader** - the icons and the emblem,
///   rasterised from their SVG (`shell/icons.rs`) - are forgotten by it, and
///   loaded and sent again where the next frame draws them. Only the
///   texture loader's: the bytes the icons were handed in as stay
///   (`Context::forget_all_images` would forget those too, and the icons
///   with them).
///
/// Only for a context that has run a frame - before that there are no
/// fonts, and what it holds still waits in its delta.
fn send_textures_again(ctx: &egui::Context) {
    #[expect(
        clippy::redundant_closure_for_method_calls,
        reason = "`FontsView::image` itself is not general enough over the view's lifetime for `Context::fonts`"
    )]
    let atlas = ctx.fonts(|fonts| fonts.image());
    ctx.tex_manager().write().set(
        egui::TextureId::default(),
        egui::epaint::ImageDelta::full(atlas, egui::epaint::TextureAtlas::texture_options()),
    );
    for loader in ctx.loaders().texture.lock().iter() {
        loader.forget_all();
    }
}

/// What the window draws: the frame (`shell`), round a page still to be
/// built. Also what its pictures are taken of, with a window that is not
/// maximised.
pub(crate) fn content(
    ui: &mut egui::Ui,
    model: &Model,
    frame: &mut shell::State,
    window: shell::Window,
) {
    // What a screen reader is told of the frame: begun before it is drawn,
    // put in place once it is (`shell/access.rs`).
    shell::access::begin(ui.ctx());
    shell::access::language(ui.ctx(), frame.speech.locale().tag());
    shell::frame(ui, model, frame, window);
    shell::access::finish(ui.ctx());
}

/// The window's own theme, which colours what Windows draws of it - its
/// edge - for the theme chosen, and Windows' own for "System"
/// (`frame_theme` in `preferences.rs`).
fn frame_theme(choice: ThemeChoice) -> Option<Theme> {
    match preferences::frame_theme(Some(choice.word()))? {
        egui::Theme::Light => Some(Theme::Light),
        egui::Theme::Dark => Some(Theme::Dark),
    }
}

/// The handle Windows knows a window by, for the dialogs that stand over
/// it; nothing where winit gives no Win32 handle.
fn handle_of(window: &Window) -> Option<isize> {
    use egui_winit::winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
    match window.window_handle().ok()?.as_raw() {
        RawWindowHandle::Win32(handle) => Some(handle.hwnd.get()),
        _ => None,
    }
}

/// A monitor as a rectangle of the desktop, in physical pixels.
fn area_of(monitor: &MonitorHandle) -> Area {
    let position = monitor.position();
    let size = monitor.size();
    Area {
        x: position.x,
        y: position.y,
        width: size.width,
        height: size.height,
    }
}

/// Puts a window that was just built, and is not visible yet, where it was
/// last closed: the position first, in physical pixels as they were written
/// down, then the size - arriving on a screen of another scale resizes the
/// window to keep its logical size, and the size set after it is the one that
/// stands - and maximised there where it was.
fn settle(window: &Window, place: Place) {
    window.set_outer_position(PhysicalPosition::new(place.x, place.y));
    let _ = window.request_inner_size(PhysicalSize::new(place.width, place.height));
    if place.maximized {
        window.set_maximized(true);
    }
}

/// Writes the window's place down as it is closed ([`standing_of`],
/// [`keep_place`]); a minimised window leaves the place before it.
fn remember_place(keeper: &Keeper, window: &Window) {
    if let Some((standing, screen)) = standing_of(window) {
        keep_place(keeper, standing, screen);
    }
}

/// Writes down the place of an open window that has stood still a moment
/// since it last moved ([`Settling`]) - where it differs from the place last
/// written or found as the window was shown, so that a window moved back to
/// where it stood, or a size Windows reports again, writes nothing.
fn remember_settled(keeper: &Keeper, shown: &mut Shown) {
    if let Some((standing, screen)) = standing_of(&shown.window)
        && shown.placed != Some(standing)
    {
        shown.placed = Some(standing);
        keep_place(keeper, standing, screen);
    }
}

/// Where the window stands: the position the outer one and the size the
/// inner one, as [`settle`] hands them back, and the screen it is on. A
/// minimised window - closed by `hwcockpit window hide` - says nothing worth
/// keeping, -32000 on either axis: nothing.
fn standing_of(window: &Window) -> Option<(Place, Option<Area>)> {
    if window.is_minimized() == Some(true) {
        return None;
    }
    let position = window.outer_position().ok()?;
    let size = window.inner_size();
    let standing = Place {
        x: position.x,
        y: position.y,
        width: size.width,
        height: size.height,
        maximized: window.is_maximized(),
    };
    Some((standing, window.current_monitor().as_ref().map(area_of)))
}

/// Hands the keeper the place a window stands at on `screen`: a maximised
/// window keeps the size it goes back to (`preferences::when_maximised`).
fn keep_place(keeper: &Keeper, standing: Place, screen: Option<Area>) {
    keeper.keep(move |preferences| {
        let place = if standing.maximized {
            preferences::when_maximised(preferences.window, standing, screen)
        } else {
            standing
        };
        preferences.window = Some(place);
    });
}

/// How long the window stands still after it moved or changed its size
/// before its place is written down: a moment, so that a drag across the
/// screen is one write and not one a frame.
const SETTLE: Duration = Duration::from_secs(1);

/// When the place of an open window is written down besides on closing: a
/// moment ([`SETTLE`]) after it last moved or changed its size, so that a
/// logoff, an update or a crash keeps where it stood (`App::about_to_wait`).
///
/// Every move puts the moment off, and a write comes only after a move that
/// came after the last write: two writes are never closer than [`SETTLE`],
/// which is a second. The write itself is the keeper's, on its own thread.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
struct Settling {
    due: Option<Instant>,
}

impl Settling {
    /// The window moved, or changed its size, at `now`.
    fn moved(&mut self, now: Instant) {
        self.due = now.checked_add(SETTLE);
    }

    /// When the place is due, while a move waits for it.
    fn due_at(self) -> Option<Instant> {
        self.due
    }

    /// Whether the place is due at `now`: once, and then nothing waits.
    fn take_due(&mut self, now: Instant) -> bool {
        if self.due.is_some_and(|due| due <= now) {
            self.due = None;
            true
        } else {
            false
        }
    }
}

/// How far a maximised window reaches past its screen on every side, in
/// points: Windows maximises a window that can be resized by its frame's
/// width beyond the work area, and without a frame of Windows' own that
/// overhang is the window's content - 8 px of the header and of the buttons
/// in its corner were off the screen on 2026-10-30. The left edge says how
/// far; Windows lets it reach as far on every side. In points of the zoom
/// in force, which the frame is laid out in.
fn overhang(window: &Window, zoom: f32) -> f32 {
    if !window.is_maximized() {
        return 0.0;
    }
    let (Some(monitor), Ok(outer)) = (window.current_monitor(), window.outer_position()) else {
        return 0.0;
    };
    let past = (monitor.position().x - outer.x).max(0);
    let points = f64::from(past) / window.scale_factor() / f64::from(zoom);
    #[expect(
        clippy::cast_possible_truncation,
        reason = "a frame's width in points fits an f32"
    )]
    let points = points as f32;
    points
}

#[cfg(test)]
mod tests {
    //! What the event loop decides by itself, without a window or a loop:
    //! when it draws, when it says the hint on closing, and how it looks for
    //! a renderer. What it draws, and what a close asks of the frame, are
    //! the harness's (`testing.rs`, `Window::take_closes`), which draws the
    //! frame as `App::paint` does.

    use super::*;

    /// A notifier that keeps the hints it was handed, title and sentence, or
    /// refuses them.
    #[derive(Debug, Default)]
    struct Hints {
        handed: Mutex<Vec<(String, String)>>,
        refuse: bool,
    }

    impl Notifier for Hints {
        fn hint(&self, title: &str, body: &str) -> Result<(), String> {
            if self.refuse {
                return Err("no notifications here".to_owned());
            }
            self.handed
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .push((title.to_owned(), body.to_owned()));
            Ok(())
        }
    }

    impl Hints {
        fn count(&self) -> usize {
            self.handed
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .len()
        }

        fn handed(&self) -> Vec<(String, String)> {
            self.handed
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .clone()
        }
    }

    /// ADR-0244: what a hand-over from the tray's menu came to reaches the
    /// notifier - the receipt of either direction, and a failure titled by
    /// its direction with its reason; one from a desk whose service cannot
    /// be reached among them, as the menu asks it (`tray::call_handover`).
    /// Neither switch of ADR-0106 is read on the way.
    #[test]
    fn the_tray_s_hand_over_says_its_receipt_and_its_failure() {
        let hints = Hints::default();
        tell_handed(true, Ok(()), &hints);
        tell_handed(false, Ok(()), &hints);
        tell_handed(false, Err(FailureCode::Unauthorized), &hints);
        let (desk, queue) = crate::bridge::hatch();
        drop(queue);
        let outcome = tray::call_handover(true, &desk)
            .map(drop)
            .map_err(|failure| failure.code);
        assert_eq!(outcome, Err(FailureCode::Unreachable));
        tell_handed(true, outcome, &hints);

        // In the language the process speaks, which another test may have
        // changed meanwhile.
        let said = |language: &str| {
            let speech = words::Speech::new(words::locale::Locale::restore(
                Some(language),
                None,
                "de-DE",
            ));
            let words = speech.host().handed;
            [
                (words.released, words.released_body),
                (words.resumed, words.resumed_body),
                (words.not_resumed, words.unauthorized),
                (words.not_released, words.unreachable),
            ]
            .map(|(title, body)| (title.to_owned(), body.to_owned()))
        };
        let handed = hints.handed();
        assert!(handed == said("de") || handed == said("en"), "{handed:?}");
    }

    /// A minimised window is not drawn, whatever asked; one that is not, or
    /// that Windows cannot say of, is.
    #[test]
    fn a_minimised_window_is_not_drawn() {
        assert!(!on_screen(Some(true)));
        assert!(on_screen(Some(false)));
        assert!(on_screen(None));
    }

    /// What egui asked to be drawn again on a clock is drawn when it is due,
    /// waited for until then - and neither while the window is minimised, when
    /// the loop just waits.
    #[test]
    fn a_repaint_egui_asked_for_waits_while_the_window_is_minimised() {
        let now = Instant::now();
        let later = now + Duration::from_millis(250);
        assert_eq!(wake(Some(now), now, true), Wake::Now);
        assert_eq!(wake(Some(later), now, true), Wake::At(later));
        assert_eq!(wake(None, now, true), Wake::Idle);
        assert_eq!(wake(Some(now), now, false), Wake::Idle);
        assert_eq!(wake(Some(later), now, false), Wake::Idle);
    }

    /// Through what `App::after_close` calls: the hint goes out on a person's
    /// close while it has not gone out, and is then to be remembered; never on
    /// the command line's close, nobody's, or once it went out.
    #[test]
    fn the_hint_on_closing_goes_out_on_a_person_s_first_close_only() {
        let hints = Hints::default();
        assert!(hint_once(Some(tray::Closer::Person), false, &hints));
        assert_eq!(hints.count(), 1);
        assert!(!hint_once(Some(tray::Closer::Person), true, &hints));
        assert!(!hint_once(Some(tray::Closer::Command), false, &hints));
        assert!(!hint_once(None, false, &hints));
        assert_eq!(hints.count(), 1, "handed over once");
    }

    /// A hint Windows would not take is not remembered, so the next close
    /// tries again.
    #[test]
    fn a_hint_that_could_not_be_handed_over_is_not_remembered() {
        let refusing = Hints {
            refuse: true,
            ..Hints::default()
        };
        assert!(!hint_once(Some(tray::Closer::Person), false, &refusing));
    }

    /// A renderer that failed is not tried again in this run; once all have
    /// failed, the window cannot be drawn until the program starts anew
    /// (decided on 2026-11-11).
    #[test]
    fn a_renderer_that_failed_is_not_tried_again() {
        let mut renderers = Renderers::default();
        assert_eq!(renderers.left().collect::<Vec<_>>(), ATTEMPTS);
        renderers
            .failed
            .push((Attempt::OpenGl, "no OpenGL adapter".to_owned()));
        assert_eq!(
            renderers.left().collect::<Vec<_>>(),
            [Attempt::Default, Attempt::Warp]
        );
        assert!(!renderers.exhausted());
        renderers
            .failed
            .push((Attempt::Default, "refused".to_owned()));
        renderers.failed.push((Attempt::Warp, "refused".to_owned()));
        assert!(renderers.exhausted());
        assert_eq!(renderers.left().count(), 0);
    }

    /// A press on the tray while no renderer can draw the window says so,
    /// in place of trying again; while one can, nothing is said and the
    /// window is opened.
    #[test]
    fn a_press_on_the_tray_says_the_window_cannot_be_drawn() {
        let hints = Hints::default();
        let mut renderers = Renderers::default();
        assert!(!undrawable(&renderers, &hints));
        assert_eq!(hints.count(), 0);
        for attempt in ATTEMPTS {
            renderers.failed.push((attempt, "refused".to_owned()));
        }
        assert!(undrawable(&renderers, &hints));
        assert!(undrawable(&renderers, &hints));
        assert_eq!(hints.count(), 2, "said on every press");
        // Not tried again either where Windows takes no notification.
        let refusing = Hints {
            refuse: true,
            ..Hints::default()
        };
        assert!(undrawable(&renderers, &refusing));
    }

    /// A window whose renderers all failed as it opened is said at once,
    /// with the words a later press on the tray says, and recorded for the
    /// next start; a notifier that takes nothing changes neither.
    #[test]
    fn a_window_no_renderer_draws_is_said_at_once_and_recorded_for_the_next_start() {
        let mut renderers = Renderers::default();
        for attempt in ATTEMPTS {
            renderers.failed.push((attempt, "refused".to_owned()));
        }
        let folder = last_run::tests::Scratch::new();
        let hints = Hints::default();
        undrawn(&renderers, Some(&folder.0), &hints);
        let said = hints.handed();
        assert_eq!(said.len(), 1, "{said:?}");
        // The process's language, which another test may have changed
        // meanwhile: the title of one of the two.
        let titles = ["de", "en"].map(|language| {
            words::Speech::new(words::locale::Locale::restore(
                Some(language),
                None,
                "de-DE",
            ))
            .host()
            .undrawable_title
        });
        assert!(titles.contains(&said[0].0.as_str()), "{said:?}");
        assert_eq!(last_run::left(&folder.0), vec![Mishap::Undrawn]);
        // Said on the press after it as well.
        assert!(undrawable(&renderers, &hints));
        assert_eq!(hints.count(), 2);
        // Without a log's folder it is said all the same.
        let refusing = Hints {
            refuse: true,
            ..Hints::default()
        };
        undrawn(&renderers, None, &refusing);
        assert_eq!(refusing.count(), 0);
    }

    /// The window's place is due a moment after it last moved, every move
    /// putting it off, once; two writes are never closer than a second.
    #[test]
    fn the_place_is_written_a_moment_after_the_window_stood_still() {
        let start = Instant::now();
        let at = |millis: u64| start + Duration::from_millis(millis);
        let mut settling = Settling::default();
        assert_eq!(settling.due_at(), None);
        assert!(!settling.take_due(at(5_000)), "nothing moved");
        settling.moved(at(0));
        settling.moved(at(400));
        settling.moved(at(800));
        assert_eq!(settling.due_at(), Some(at(1_800)));
        assert!(!settling.take_due(at(1_799)));
        assert!(settling.take_due(at(1_800)));
        assert!(!settling.take_due(at(1_801)), "once");
        assert_eq!(settling.due_at(), None);
        // The next write needs a move after this one, and a second after it.
        settling.moved(at(1_850));
        assert!(!settling.take_due(at(2_799)));
        assert!(settling.take_due(at(2_850)));
        assert!(SETTLE >= Duration::from_secs(1));
    }

    /// OpenGL first, then wgpu's own choice, then WARP - Direct3D 12, with an
    /// adapter picked by the window rather than wgpu's preference.
    #[test]
    fn the_renderers_are_tried_opengl_then_wgpu_s_choice_then_warp() {
        assert_eq!(ATTEMPTS, [Attempt::OpenGl, Attempt::Default, Attempt::Warp]);
        let WgpuSetup::CreateNew(warp) = Attempt::Warp.configuration().wgpu_setup else {
            panic!("WARP is set up anew");
        };
        assert_eq!(warp.instance_descriptor.backends, wgpu::Backends::DX12);
        assert!(warp.native_adapter_selector.is_some());
        if std::env::var_os("WGPU_BACKEND").is_none() {
            let WgpuSetup::CreateNew(opengl) = Attempt::OpenGl.configuration().wgpu_setup else {
                panic!("OpenGL is set up anew");
            };
            assert_eq!(opengl.instance_descriptor.backends, wgpu::Backends::GL);
        }
    }

    /// WARP is the Direct3D 12 adapter that draws on the processor - not a
    /// graphics card on Direct3D 12, nor a processor's rasteriser on
    /// another backend.
    #[test]
    fn warp_is_direct3d_12_on_the_processor() {
        use wgpu::{AdapterInfo, Backend, DeviceType};
        assert!(is_software(&AdapterInfo::new(
            DeviceType::Cpu,
            Backend::Dx12
        )));
        assert!(!is_software(&AdapterInfo::new(
            DeviceType::DiscreteGpu,
            Backend::Dx12
        )));
        assert!(!is_software(&AdapterInfo::new(
            DeviceType::IntegratedGpu,
            Backend::Dx12
        )));
        assert!(!is_software(&AdapterInfo::new(
            DeviceType::Cpu,
            Backend::Gl
        )));
    }

    /// WARP's device and queue, from Direct3D 12's adapters.
    fn warp_device() -> (wgpu::Device, wgpu::Queue) {
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor {
            backends: wgpu::Backends::DX12,
            ..wgpu::InstanceDescriptor::new_without_display_handle()
        });
        let adapters = pollster::block_on(instance.enumerate_adapters(wgpu::Backends::DX12));
        let warp = adapters
            .iter()
            .find(|adapter| is_software(&adapter.get_info()))
            .unwrap_or_else(|| {
                let infos: Vec<_> = adapters.iter().map(wgpu::Adapter::get_info).collect();
                panic!("no WARP among {infos:?}")
            });
        pollster::block_on(warp.request_device(&wgpu::DeviceDescriptor::default()))
            .expect("WARP gives a device")
    }

    /// The last way out is there on this machine as on every Windows 10 and
    /// 11: Direct3D 12 lists WARP among its adapters, and it gives a device.
    #[test]
    fn warp_is_found_among_direct3d_12_s_adapters_and_gives_a_device() {
        let _ = warp_device();
    }

    /// An error of the renderer's device is said in the log and is no panic,
    /// and the loss of the device wakes the loop with the renderer's number -
    /// on WARP, which every Windows 10 and 11 has, its device lost by
    /// destroying it, which wgpu reports as a reset of the driver is.
    #[test]
    fn a_renderer_s_errors_are_said_and_its_loss_wakes_the_loop() {
        let (device, _queue) = warp_device();
        let (sender, woken) = mpsc::channel();
        watch_device(&device, 7, move |event| {
            let _ = sender.send(event);
        });
        // Mapped as it is made, at a size no multiple of four: a validation
        // error, which ended the test in a panic without the handler.
        let _ = device.create_buffer(&wgpu::BufferDescriptor {
            label: None,
            size: 3,
            usage: wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: true,
        });
        assert!(woken.try_recv().is_err(), "an error is no loss");
        device.destroy();
        let _ = device.poll(wgpu::PollType::wait_indefinitely());
        let event = woken
            .recv_timeout(Duration::from_secs(10))
            .expect("the loss is told");
        assert!(matches!(event, UserEvent::Lost(7)), "{event:?}");
    }

    /// The loss of the renderer that draws the window puts a new one in its
    /// place; that of one whose place was taken already, or one gone with an
    /// earlier window, or while there is none, does nothing.
    #[test]
    fn a_lost_renderer_is_replaced_while_it_draws_the_window() {
        assert!(swaps(Some(3), 3));
        assert!(!swaps(Some(4), 3));
        assert!(!swaps(None, 3));
    }

    /// One frame of a context that shows text and the icons, as the window
    /// shows them (`shell/icons.rs`).
    fn a_frame_of(ctx: &egui::Context, text: &str) -> egui::FullOutput {
        ctx.run_ui(egui::RawInput::default(), |ui| {
            ui.label(text);
            let square = egui::Rect::from_min_size(egui::pos2(10.0, 40.0), egui::vec2(16.0, 16.0));
            shell::icons::paint(
                ui,
                shell::icons::Icon::Settings,
                square,
                egui::Color32::WHITE,
            );
            shell::icons::emblem(ui, square.translate(egui::vec2(24.0, 0.0)));
        })
    }

    /// Decided on 2026-11-14: a new renderer for the same context is given
    /// every texture the next frame draws with - the font atlas whole, before
    /// the glyphs the frame adds to it, and the icons -, on WARP through
    /// egui-wgpu's own renderer. Without them it drew the frame with textures
    /// missing, and the first part of the atlas it was sent ended the program
    /// (`send_textures_again`).
    #[test]
    fn a_new_renderer_is_given_every_texture_the_window_draws_with() {
        let ctx = egui::Context::default();
        look::apply(&ctx, true);
        // Drawn by the renderer that is lost then: what it was sent is gone
        // with it.
        let mut before = a_frame_of(&ctx, "Lüfter");
        assert!(
            !before.textures_delta.set.is_empty(),
            "the first frame sends"
        );
        before.textures_delta.clear();
        // Two frames more without anything new, so that nothing is waiting.
        for _ in 0..2 {
            a_frame_of(&ctx, "Lüfter").textures_delta.clear();
        }

        send_textures_again(&ctx);
        // New glyphs as well: a part of the atlas on top of it.
        let mut after = a_frame_of(&ctx, "Pumpe 42 °C, Wärme");

        let (device, queue) = warp_device();
        let mut renderer = egui_wgpu::Renderer::new(
            &device,
            wgpu::TextureFormat::Rgba8Unorm,
            RendererOptions::default(),
        );
        let mut parts_of_nothing = Vec::new();
        for (id, deltas) in after.textures_delta.set.drain() {
            for delta in deltas {
                // A part of a texture the renderer does not have is
                // egui-wgpu's panic; counted here instead.
                if delta.pos.is_some() && renderer.texture(&id).is_none() {
                    parts_of_nothing.push(id);
                } else {
                    renderer.update_texture(&device, &queue, id, &delta);
                }
            }
        }
        after.textures_delta.clear();
        assert_eq!(parts_of_nothing, Vec::new());
        let drawn: Vec<egui::TextureId> = ctx
            .tessellate(after.shapes, after.pixels_per_point)
            .into_iter()
            .filter_map(|clipped| match clipped.primitive {
                egui::epaint::Primitive::Mesh(mesh) => Some(mesh.texture_id),
                egui::epaint::Primitive::Callback(_) | egui::epaint::Primitive::Clear(_) => None,
            })
            .collect();
        // The atlas and the two images at least.
        let mut distinct = drawn.clone();
        distinct.sort_unstable();
        distinct.dedup();
        assert!(distinct.len() >= 3, "{distinct:?}");
        for id in &drawn {
            assert!(renderer.texture(id).is_some(), "{id:?} of {distinct:?}");
        }
    }
}
