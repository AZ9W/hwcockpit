// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The window of HardwareCockpit, built in egui (ADR-0218).
//!
//! One process for the window and the tray: the bridge talks to the service
//! on a thread of its own (`bridge.rs`), what it learns is kept in the
//! [`model::Model`], and the event loop (`app.rs`) draws it while a window is
//! open and keeps the tray while none is.

#![forbid(unsafe_code)]
// An index or a slice out of range is a panic that `unwrap_used` does not see:
// `get`, iterators and checked splits instead. Turned on as a ratchet: a file
// that already indexed says so at its top with `#[expect]`, to be dropped when
// the file is next worked on, and a new file is held to it from the start.
// Tests may index; `clippy.toml` allows it there.
#![warn(clippy::indexing_slicing)]
// No console window behind the window in a release build.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
// What of the window does not depend on egui, named at this root so that
// every file says `crate::bridge::…` whichever side of the line a module is
// on (ADR-0226): the pipe and the pages' questions, what Windows says of
// the service, and the logic of a few pages.
use hwcockpit_ui_core::{
    bridge, builds, calibration, curve_picks, drives, extent, extremes, fan_header, memory, proof,
    requests, service,
};
// The service's alarms, as the light and the events page read them (ADR-0105).
mod alarms;
// The saved copies of the configuration, and putting one back (ADR-0069).
mod backups;
// The batteries the service reads, as the window says them (ADR-0186).
mod battery;
// The diagnostic bundle (ADR-0017), and its cleaning of a session's names,
// which the detailed report's text goes through as well.
mod bundle;
// The charts the pages share, and the hour they draw.
#[cfg_attr(
    not(test),
    expect(
        dead_code,
        reason = "the pages take up the small hours, the rings and the bows as they are built (ADR-0218)"
    )
)]
mod charts;
// What the frame and the pages share by kind: the tip.
mod components;
// The programs that deliver sensors of their own (ADR-0214).
mod consents;
// What a configuration holds, counted for the import and the restore.
mod contents;
// What the window asks of Windows for its service: starting it, elevated.
mod control;
// What a core is, said beside its clock (ADR-0050).
mod cores;
// The curve editor's state and what it reckons with.
mod curves;
// The custom sensors: their rules, and their value worked out in the window
// (ADR-0022, ADR-0111).
mod custom;
// The detailed report, the service's binary run elevated (ADR-0187).
mod detailed;
// Which device a sensor belongs to, and what it is called.
mod devices;
// The dialogs a page or the frame opens.
mod dialogs;
// How the emergency rule holds, read off the status (ADR-0139).
mod emergency;
// The occasions the service named, paired into things that happened
// (ADR-0030, ADR-0075).
mod events;
// The configuration as a file, and the names files are offered under
// (F-041, ADR-0023).
mod files;
// What the pages ask the service for on a clock: the drives, the
// interfaces, the programs.
mod inventory;
// What the last run of the window left to be said at this start: a panic,
// a run without a renderer.
mod last_run;
mod logging;
// The service's log as the window lists it, and the asking for it.
mod logs;
#[cfg_attr(
    not(test),
    expect(
        dead_code,
        reason = "the frame and the pages take up the tokens as they are built (ADR-0218)"
    )
)]
mod look;
// Every output to the BIOS and back (ADR-0037).
mod handover;
// The memory modules the firmware lists, put together and named in a line.
mod memory_modules;
// A made-up service in place of the pipe, with `--mock` - for development,
// never in a build that ships (`Cargo.toml`, feature `mock`).
#[cfg(feature = "mock")]
mod mock;
mod model;
// Windows notifications for an emergency, a lost service and a high alarm
// (ADR-0106, ADR-0114).
mod notify;
// What keeps an output with its board once a profile drives it (ADR-0173).
mod owed;
// What the page "Ausgänge" is handed.
mod outputs;
// Stopping, restarting and disabling the service, on a person's say-so.
mod stopping;
// Installing the kernel driver from the window (ADR-0013).
mod installing;
// The setup package's script, held to the window it installs (ADR-0219).
#[cfg(test)]
mod installer_script;
// The window's one identification of an output.
mod identify;
// The pages, as they are built.
mod pages;
// The window's pictures, drawn from the made-up service. Two attributes, as
// all code built only as a test is written
// (`docs/05-development/rust-guidelines.md`, "What Clippy counts as a test").
#[cfg(test)]
#[cfg(feature = "mock")]
mod pictures;
// An answer asked for on a clock while somebody reads it.
mod polled;
// What the processor's page is drawn from (ADR-0049, ADR-0092).
mod processor;
// A reading that is not valid, and how the window says so (ADR-0117).
mod quality;
// What the window keeps of its own in `ui.json` (ADR-0017).
mod preferences;
// What the first-run setup writes (ADR-0018, ADR-0019, ADR-0193).
mod presets;
// The first-run setup.
mod setup;
// The frame: header, side bar, status bar round the page.
mod shell;
// The window's own sources as its tests read them, without their test code.
#[cfg(test)]
mod sources;
// How full a drive is (ADR-0149).
mod space;
// How the machine stands, as the tray icon says it (ADR-0106).
mod standing;
// What the processor's telemetry reads (ADR-0184).
mod telemetry;
// The whole window against the made-up service, for tests: keys, the
// pointer, the size, time, and what a screen reader is told (ADR-0218,
// "The made-up service"). Two attributes, as for the pictures above.
#[cfg(test)]
#[cfg(feature = "mock")]
mod testing;
// Exporting and importing the configuration (F-041, ADR-0023).
mod transfer;
// The tray icon and its menu (F-053).
mod tray;
// What the bridge says, watched for the tray and the notifications.
mod watch;
// What the emergency rules watch on this machine and what not (NF-014,
// ADR-0253).
mod watched;
// The names the service gives in English, in the window's language.
mod wiring;
// Everything the window and the tray say, in German and English, in one
// catalogue (ADR-0218).
#[cfg_attr(
    not(test),
    expect(
        dead_code,
        reason = "a few of the catalogue's texts are said by no page, only checked by its tests"
    )
)]
mod words;

use std::sync::{Arc, Mutex};

use egui_winit::winit::event_loop::{EventLoop, EventLoopProxy};
use hwcockpit_platform::desktop::activator;
use hwcockpit_platform::instance::{self, Claimed};

use crate::app::{App, UserEvent};
use crate::bridge::{PipeConnector, Shared};
use crate::model::{Clock, Feed, Model};
use crate::notify::{Notifier, Occasions, Press};
use crate::watch::Watch;

/// The name of the autostart entry, and of the single-instance slot - the
/// one `hwcockpit window show|hide` signals (ADR-0027).
const NAME: &str = instance::INTERFACE;

/// The argument that starts the program into the tray, without a window.
const MINIMIZED: &str = "--minimized";

fn main() {
    // Before anything can load a library: a DLL beside the working directory or
    // on a path the user can write to is otherwise searched before System32 -
    // the drawing backends' libraries among what this process loads while it
    // runs. Not fatal: a window that could not narrow its search is no worse
    // off than every build before this one. Said once there is a log to say it
    // in.
    let dll_search = hwcockpit_platform::restrict_dll_search();
    let arguments = readable(std::env::args_os());
    // Where the window keeps its own files, decided before anything reads
    // its preferences or opens its log.
    let own = own_folder(&arguments);
    // First of all, so that everything after it can be told about (ADR-0017).
    // Without a file the program carries on: a missing log is no reason to
    // leave somebody without their fans' window.
    let log = logging::install(own.as_ref().map(|own| own.join("logs")));
    // What the last run left to be said - a panic, a run without a
    // renderer - read before this run can record anything of its own, and
    // said once the tray stands (`last_run.rs`).
    let log_folder = log.as_ref().ok().cloned();
    let left = log_folder.as_deref().map_or_else(Vec::new, last_run::left);
    // Straight after it: a panic from here on is a line in the file, and not
    // a window that is simply gone, and the next start says it
    // (`logging::report_panics`).
    logging::report_panics(log_folder.clone());
    say_the_start(log.as_ref(), dll_search);

    // Started by Windows for a press on a notification in the notification
    // centre (ADR-0245): where the press leads, before anything else. A start
    // that brings no press it knows ends here, as a press on a hint asks for
    // nothing.
    let pressed = if activator::started_by_windows(&arguments) {
        match activated() {
            Some(press) => Some(press),
            None => return,
        }
    } else {
        None
    };
    // Read first: a window against the made-up service claims no slot below.
    #[cfg(feature = "mock")]
    let claims = !mock::asked(&arguments);
    #[cfg(not(feature = "mock"))]
    let claims = true;

    // Before a window and before a tray icon, because both would otherwise be
    // a second of their kind. Not for a window against the made-up service:
    // it is no second HardwareCockpit, and an installed one running beside it would
    // otherwise be shown in its place and this one end.
    let instance = match claims.then(|| instance::claim(NAME)) {
        None => None,
        Some(Ok(Claimed::Ours(instance))) => Some(instance),
        Some(Ok(Claimed::Running(beacon))) => {
            // Started again because they want the window: hand them the one
            // that exists and end here - opened where the press leads, for a
            // start Windows made for one.
            hand_over(pressed, &beacon);
            return;
        }
        // A second window is better than none: carry on unguarded, and say so.
        Some(Err(problem)) => {
            tracing::warn!(
                problem = %problem,
                "the single-instance check failed - carrying on unguarded"
            );
            None
        }
    };

    speak_as_stored(own.is_some());
    // The made-up service after the language, which names its setup's
    // profiles and curves (`config.rs`).
    #[cfg(feature = "mock")]
    let made_up = mock::from_arguments(&arguments, &*words::current());

    let event_loop = match EventLoop::<UserEvent>::with_user_event().build() {
        Ok(event_loop) => event_loop,
        Err(error) => {
            tracing::error!(%error, "no event loop - the interface cannot start");
            return;
        }
    };
    let proxy = event_loop.create_proxy();
    if let Some(instance) = &instance {
        listen_for_others(instance, &proxy);
    }
    // This process is HardwareCockpit now, started for a press: the window opens
    // where it leads, once the loop runs.
    if let Some(press) = pressed {
        let _ = proxy.send_event(UserEvent::Pressed(press));
    }

    // The hatch the window puts its questions through - the log's lines so
    // far; held by the application for the life of the program, so that the
    // bridge does not see it closed. Before Windows' side, whose export and
    // bundle ask the service through it.
    let (desk, jobs) = bridge::hatch();

    #[cfg(feature = "mock")]
    let (control, clock, notifier) = made_up.as_ref().map_or_else(
        || windows(desk.clone()),
        |made_up| (made_up.control(), made_up.clock(), made_up.notifier()),
    );
    #[cfg(not(feature = "mock"))]
    let (control, clock, notifier) = windows(desk.clone());

    // On a thread of its own: it spends its life waiting for the next frame,
    // and the window has to stay answerable meanwhile.
    let model = Arc::new(Mutex::new(Model {
        clock,
        ..Model::default()
    }));
    // The model's feed, and beside it the tray and the notifications, which
    // work whether or not a window is open (`watch.rs`).
    let occasions = Arc::new(Mutex::new(Occasions::default()));
    let watch = watching(&model, &proxy, &notifier, &occasions);
    let shared = Shared::new();
    let spawned = std::thread::Builder::new()
        .name("hwcockpit-ui-bridge".to_owned())
        .spawn(move || {
            #[cfg(feature = "mock")]
            if let Some(made_up) = made_up {
                bridge::run(made_up, &watch, &shared, &jobs);
                return;
            }
            bridge::run(PipeConnector::default(), &watch, &shared, &jobs);
        });
    if let Err(error) = spawned {
        tracing::error!(%error, "no bridge thread - the interface cannot start");
        return;
    }
    // Without it the lost service is not told; everything else works.
    if let Err(error) = watch::count_the_seconds(occasions, Arc::clone(&notifier)) {
        tracing::warn!(%error, "no thread to count the seconds without the service");
    }

    // Into the tray alone, or opened where a press leads - by the event sent
    // above, not at the start.
    let start_hidden = pressed.is_some() || arguments.iter().any(|argument| argument == MINIMIZED);
    let app = App::new(model, proxy, !start_hidden, control, desk, notifier)
        .remembering(log_folder, left);
    // What the made-up address fixes of the window itself.
    #[cfg(feature = "mock")]
    let app = fixed_by_mock(app, &arguments);
    let mut app = app;
    if let Err(error) = event_loop.run_app(&mut app) {
        tracing::error!(%error, "the event loop ended");
    }
    // Held to here: dropping it would free the name and let a second
    // instance start after all.
    drop(instance);
}

/// The program's arguments as text. One that is no valid Unicode - Windows
/// hands over half of a surrogate pair as readily as a whole character - is
/// read with that part replaced (U+FFFD), where `std::env::args` would end the
/// program in a panic before the tray stands. No argument the program knows has
/// such a part, so an argument read this way is one it does not know.
fn readable(arguments: impl IntoIterator<Item = std::ffi::OsString>) -> Vec<String> {
    arguments
        .into_iter()
        .map(|argument| argument.to_string_lossy().into_owned())
        .collect()
}

/// Where the window keeps its own files - its preferences, its log and what
/// a run leaves for the next: the person's (nothing here), or with `--mock`
/// a folder of the made-up service's own, so that a run against it leaves
/// the installed window's alone (`mock::own_folder`). Its preferences are
/// sent there before anything reads them (`preferences::keep_in`); the log
/// is the caller's to install there.
fn own_folder(arguments: &[String]) -> Option<std::path::PathBuf> {
    #[cfg(feature = "mock")]
    {
        let own = mock::own_folder(arguments);
        if let Some(own) = &own {
            preferences::keep_in(own);
        }
        own
    }
    #[cfg(not(feature = "mock"))]
    {
        let _ = arguments;
        None
    }
}

/// Speaks as the person chose, before the tray says its first word
/// (`words.rs`): the language picked in the installer where `ui.json` has
/// none yet, then the language and the unit `ui.json` names. Not the
/// installer's into a made-up window's own preferences (`made_up`): that
/// choice is the installed window's, and a made-up window that took it would
/// store it where nobody chose it.
fn speak_as_stored(made_up: bool) {
    if !made_up {
        preferences::adopt_installer_language(
            hwcockpit_platform::desktop::language::installer_language,
        );
    }
    words::adopt(&preferences::load());
}

/// What other programs ask of this instance, woken through the event loop's
/// proxy: a later start asks for this window rather than opening one, and the
/// command line asks to close it (ADR-0027); a process Windows started for a
/// press in the notification centre asks for it opened where the press leads
/// (ADR-0245).
fn listen_for_others(instance: &instance::Instance, proxy: &EventLoopProxy<UserEvent>) {
    let for_second_start = proxy.clone();
    instance.when_asked(move || {
        let _ = for_second_start.send_event(UserEvent::Show);
    });
    let for_command_line = proxy.clone();
    instance.when_asked_to_hide(move || {
        let _ = for_command_line.send_event(UserEvent::Hide);
    });
    let for_a_press = proxy.clone();
    instance.when_asked_to_open(move |signal| {
        if let Some(press) = Press::of_signal(signal) {
            let _ = for_a_press.send_event(UserEvent::Pressed(press));
        }
    });
}

/// How long a process Windows started for a press waits for the press
/// itself once its class is registered. Windows makes the call at once
/// (`hwcockpit_platform::desktop::activator`); a margin, not an estimate.
const ACTIVATION_WITHIN: std::time::Duration = std::time::Duration::from_secs(10);

/// Where a press in the notification centre leads, received in a process
/// Windows started for it; nothing where none came, where it carried
/// nothing this build knows - a hint carries nothing -, or where the class
/// could not be registered. Each said in the log.
fn activated() -> Option<Press> {
    match activator::receive(ACTIVATION_WITHIN) {
        Ok(Some(launch)) => {
            let press = Press::from_launch(&launch);
            tracing::info!(
                launch,
                ?press,
                "started for a press in the notification centre"
            );
            press
        }
        Ok(None) => {
            tracing::warn!("started for a press in the notification centre, and none came");
            None
        }
        Err(problem) => {
            tracing::warn!(
                problem = %problem,
                "started for a press in the notification centre, and could not take it"
            );
            None
        }
    }
}

/// Hands a second start over to the HardwareCockpit that runs: where a press leads,
/// for a start Windows made for one (`hwcockpit_platform::instance`,
/// `Signal::Alarms` and `Signal::Events`), else only the window shown.
///
/// A HardwareCockpit that does not listen for the press - one starting at this
/// moment, before it has made its events - is at least shown.
fn hand_over(pressed: Option<Press>, beacon: &instance::Beacon) {
    if let Some(press) = pressed {
        match instance::signal(NAME, press.signal()) {
            Ok(true) => return,
            Ok(false) => tracing::warn!(
                ?press,
                "the running HardwareCockpit does not listen for a press"
            ),
            Err(problem) => {
                tracing::warn!(?press, problem = %problem, "the running HardwareCockpit could not be told of a press");
            }
        }
    }
    let _ = beacon.ask_to_show();
}

/// The bridge's listener: the model's feed and the tray's, woken through
/// the event loop's proxy - the model and the watch name no event loop
/// (ADR-0226). A loop that has ended has nobody left to wake, and no tray.
fn watching(
    model: &Arc<Mutex<Model>>,
    proxy: &EventLoopProxy<UserEvent>,
    notifier: &Arc<dyn Notifier>,
    occasions: &Arc<Mutex<Occasions>>,
) -> Watch {
    let waking = proxy.clone();
    let feed = Feed::new(
        Arc::clone(model),
        Arc::new(move || {
            let _ = waking.send_event(UserEvent::Data);
        }),
    );
    let to_tray = proxy.clone();
    Watch::new(
        feed,
        Box::new(move |shows| {
            let _ = to_tray.send_event(UserEvent::Tray(shows));
        }),
        Arc::clone(notifier),
        Arc::clone(occasions),
    )
}

/// The first lines of the log: the version and where the log is written, and a
/// DLL search that could not be narrowed, which happened before there was a log
/// to say it in.
fn say_the_start(
    log: Result<&std::path::PathBuf, &String>,
    dll_search: Result<(), hwcockpit_platform::PlatformError>,
) {
    tracing::info!(
        version = env!("CARGO_PKG_VERSION"),
        log = log.map_or_else(|_| "none".to_owned(), |place| place.display().to_string()),
        "interface starting"
    );
    // Worth a line either way: a hardening measure that quietly did not take
    // hold is one the security model should not keep claiming.
    if let Err(error) = dll_search {
        tracing::warn!(problem = %error, "the DLL search path could not be narrowed");
    }
}

/// The zoom the made-up address asks for, in place of the stored one, the
/// contrast theme and the animations it fixes, whether the notice before
/// the setup counts as read (`mock::zoom_from`, `mock::look_from`,
/// `mock::told_from`), and the tray's tooltip marked as the made-up
/// service's (`tray::marked`).
#[cfg(feature = "mock")]
fn fixed_by_mock(app: App, arguments: &[String]) -> App {
    let app = match mock::zoom_from(arguments) {
        Some(factor) => app.zoomed(factor),
        None => app,
    };
    let app = app.looking(mock::look_from(arguments));
    let app = match mock::told_from(arguments) {
        Some(read) => app.told(read),
        None => app,
    };
    if mock::asked(arguments) {
        let wifi = mock::address::Address::from_arguments(arguments).wifi;
        app.searching(mock::wireless::source(wifi)).made_up()
    } else {
        app
    }
}

/// What "Dienst starten" asks, the clock the window's moments are read by
/// and what shows a notification, where no made-up service stands in for
/// them: Windows and the wall clock. The made-up service brings its own,
/// whose notifications are kept and never shown (`mock.rs`). Windows' side
/// asks the service through `desk` for the export and the bundle.
fn windows(desk: bridge::Desk) -> (Arc<dyn control::Control>, Clock, Arc<dyn Notifier>) {
    (
        Arc::new(control::Host::new(desk)),
        Clock::default(),
        Arc::new(notify::Toasts::default()),
    )
}

#[cfg(test)]
mod tests {
    use std::ffi::OsString;
    use std::os::windows::ffi::OsStringExt;

    use super::{MINIMIZED, readable};

    /// An argument that is no valid Unicode is read with that part replaced,
    /// the others as they were - and no panic.
    #[test]
    fn an_argument_that_is_no_unicode_is_read_rather_than_panicked_over() {
        let half_a_pair = OsString::from_wide(&[u16::from(b'-'), 0xD800]);
        let read = readable([
            OsString::from("hwcockpit-ui.exe"),
            half_a_pair,
            OsString::from(MINIMIZED),
        ]);
        assert_eq!(read, ["hwcockpit-ui.exe", "-\u{FFFD}", MINIMIZED]);
    }
}
