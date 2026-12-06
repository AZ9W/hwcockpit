// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Windows notifications for an emergency, a lost service and a high alarm
//! (ADR-0106, ADR-0114, ADR-0245).
//!
//! Three occasions and no fourth: an emergency begins - the emergency rule
//! takes hold of at least one output (ADR-0139) -, the connection to the
//! service has been gone for more than ten seconds, and the service raises a
//! high-priority alarm (ADR-0105) - a pump or a CPU fan that stands still, an
//! emergency rule without a source. Each is a case in which the machine is no
//! longer protected as configured, and each has to reach somebody whose window
//! is closed - which is the normal state of this program (F-053). So the
//! process sends them from what the bridge says, whether or not a window is
//! open, not the window. Medium alarms do not interrupt (ADR-0106).
//!
//! # Once per occasion
//!
//! [`Occasions`] is the whole of the timing, kept apart from the
//! notifications themselves so that it can be tested without one:
//!
//! - **Emergency:** one notification when the rule takes hold of outputs,
//!   none while it holds them, none when it lets go - the light and the
//!   Events page carry that. A connection that breaks and comes back while
//!   the rule still holds them is the same emergency; one that comes back to
//!   a machine where it has let go ends it. **None at all where the rule
//!   holds and has nothing to move** (ADR-0139): that is no emergency, and
//!   `standing::emergency_holds` does not say one. Until 2026-10-12 it was
//!   told like the other, some seventy times a day on a notebook HardwareCockpit
//!   regulates nothing on. An output regulated again while the rule holds
//!   begins an emergency, and is told then. A gap in a graphics card's or a
//!   drive's reading through which its rule stands is the same emergency,
//!   and the reading back tells nothing: the status says the emergency
//!   through the gap, although no output of the frame is held for it then
//!   (`emergency` of `system.status`; decided on 2026-11-21).
//! - **Service lost:** one notification once the connection has been gone for
//!   more than [`LOST_AFTER`], and none again until it has come back and gone
//!   again. A service restarted for an update is back well within that.
//!
//! [`Announced`] does the same for the alarms:
//!
//! - **High alarm:** one notification per alarm number, the first time the
//!   status lists it as raised and not acknowledged; none when it clears, none
//!   when it is acknowledged, none when it comes back under its number
//!   (ADR-0114). The emergency's own alarm is left out: the emergency's
//!   notification above says it already, with its source and temperature.
//!   Behind the emergency's switch, `notify_emergency`.
//!
//! # Heard, or not
//!
//! The emergency and a high alarm are the two kinds of occasion that mean the
//! machine is not protected as configured: their notifications play Windows'
//! default sound and stand long enough to be read ([`Occasion::urgency`],
//! ADR-0245). The lost service stays short and silent, and so does every hint
//! below. Windows' own settings - do not disturb, the sound per program - apply
//! on top.
//!
//! # A connection that was never there was not lost
//!
//! The ten seconds are counted from the moment a connection this process had
//! went away - not from its own start. A window started on a machine where
//! the service is not running shows the grey icon and "Keine Verbindung"
//! from its first second; what it does not do is interrupt every logon of a
//! machine somebody has taken the service off.
//!
//! # Sleep
//!
//! Going to sleep breaks the connection, and the machine may stay asleep for
//! hours. Time the process did not run is not counted: a tick that comes more
//! than [`ASLEEP_AFTER`] after the one before means the process was stopped -
//! by sleep, or by anything else that freezes it - and the count begins
//! again from that tick. That holds whether or not the clock went on during
//! the sleep, which Windows does not promise either way for `Instant`.
//!
//! # And one hint, once
//!
//! Not an occasion and not behind a switch: the first time a person closes the
//! window, the process says once that HardwareCockpit keeps running in the
//! notification area, and how to get the window back or end it
//! (`App::after_close` in `app.rs`, which decides with `tray::hint_due`). It
//! comes once per user and never again (`close_hint_shown` in `ui.json`), so it
//! is no interruption of the kind the switches exist for - and the two switches
//! name their occasions, an emergency and a lost service (ADR-0106): somebody
//! who switched one off has said nothing about this. Windows' own settings
//! apply to it as to the others. It goes through the same [`Notifier`].
//!
//! # And what the tray's hand-over came to
//!
//! Not an occasion either, and not behind a switch: "Alles ans BIOS" and
//! "Regelung wieder aufnehmen" from the tray's menu say what came of them -
//! the receipt, or that it did not come about and why (ADR-0244;
//! `tell_handed` in `app.rs`, the words from `tray::handed_notice`). They
//! answer a press made a moment ago where it was made, as the window's
//! receipt answers a press in the window, and the two switches name other
//! occasions. As hints, through the same [`Notifier`]: a press on one does
//! nothing.
//!
//! # Through Windows, or into a record
//!
//! A [`Notifier`] shows them: [`Toasts`] hands each to Windows
//! (`hwcockpit_platform::desktop::toast`), and the made-up service of `--mock` has a
//! recorder in its place (`mock/notices.rs`), so that a window run against
//! it never reaches the notification centre of the machine it runs on.
//!
//! # Under which name
//!
//! The program's identifier, `hwcockpit.ui`, which the installer gives the
//! start menu's shortcut - except for a program run from `target\debug` or
//! `target\release`, which no shortcut names and whose toasts Windows would
//! not show under it; those go out under Windows PowerShell's name
//! ([`app_id_for`]).
//!
//! # Clicking one
//!
//! Where a press leads is the occasion's ([`Occasion::press`], [`Press`]): the
//! emergency's and a high alarm's to the header's list of alarms, opened, while
//! an alarm is open, and to the Events page once none is (ADR-0245); the lost
//! service's to the Events page, as every press led before (ADR-0106). The
//! window decides between the list and the page when the press comes
//! (`State::notification_pressed` in `shell/state.rs`).
//!
//! A press reaches the window two ways:
//!
//! - **On screen, while this process runs:** the event loop hands the
//!   [`Notifier`] what a press does ([`Notifier::when_pressed`], from
//!   `App::new` in `app.rs`), [`Toasts`] has each toast call it with the
//!   occasion's press (`hwcockpit_platform::desktop::toast::show`), and the
//!   loop opens the window there (`UserEvent::Pressed` in `app.rs`).
//! - **Later, in the notification centre:** each toast carries its press as
//!   its `launch` ([`Press::launch`]); Windows starts the program for it
//!   through the COM class the installer registers
//!   (`hwcockpit_platform::desktop::activator`), and the process it started
//!   tells a running HardwareCockpit where the press leads, or becomes HardwareCockpit and
//!   opens the window there itself (`main` in `window.rs`). Not yet tried on
//!   an installed package.
//!
//! An installed HardwareCockpit may hear of one press on screen both ways; the
//! second opens what the first opened. The hints below are no occasion and
//! go out without a press and without a `launch` ([`Notifier::hint`]): a
//! press on one asks for nothing. The made-up service's recorder presses
//! each occasion it keeps two seconds later where `--mock-notice=pressed`
//! asks it to (`mock/notices.rs`).

use std::path::Path;
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

use hwcockpit_ipc::{Alarm, Frame, Layout, SystemInfo, SystemStatus};
use hwcockpit_platform::desktop::toast::{Toast, Urgency};
use hwcockpit_platform::instance::Signal;

use crate::preferences::{self, Notifications};
use crate::standing::Urgent;
use crate::words::{self, Host, Speech};

/// How long the connection has to be gone before anybody is told.
///
/// The figure of ADR-0106: longer than a restart of the service during an
/// update, and longer than the moment of going to sleep.
pub(crate) const LOST_AFTER: Duration = Duration::from_secs(10);

/// How often the process looks whether the connection has been gone long
/// enough.
pub(crate) const TICK: Duration = Duration::from_secs(1);

/// A gap between two ticks beyond which the process was not running.
///
/// Five ticks. A thread that sleeps for one second and wakes after five did
/// not oversleep on a machine that was awake.
pub(crate) const ASLEEP_AFTER: Duration = Duration::from_secs(5);

// A tick has to fit into the gap many times over, or every tick is a sleep.
// Checked by the compiler rather than by a comment somebody forgets to read.
const _: () = assert!(2 * TICK.as_secs() < ASLEEP_AFTER.as_secs());
const _: () = assert!(ASLEEP_AFTER.as_secs() < LOST_AFTER.as_secs());

/// How far two reckonings of when the service started may lie apart and
/// still be the same run of it.
///
/// The status gives the uptime in whole seconds, and it is a moment old when
/// it is read; five seconds cover both many times over. Nothing restarts
/// the service and raises an alarm within five seconds of the last start.
pub(crate) const SAME_RUN: Duration = Duration::from_secs(5);

/// The program's identifier, which the installer gives the start menu's
/// shortcut as its `AppUserModelID` (`crates/hwcockpit-ui/windows/shortcut.nsh`,
/// held to this by a test in `installer_script.rs`).
pub(crate) const APP_ID: &str = "hwcockpit.ui";

// The titles and sentences of the notifications are in the words of the tray
// and the notifications (`words.rs`, `Host`: `emergency_title`,
// `emergency_no_source`, `trigger`, `lost_title`, `lost_body`, and the
// alarms' words), because they are said while no window exists.

/// When each of the two occasions is due.
#[derive(Debug, Default)]
pub(crate) struct Occasions {
    /// Whether there was an emergency at the last look.
    emergency: bool,
    /// Whether this process has had a connection at all.
    ever_connected: bool,
    /// Since when the connection has been gone, counted in time the process
    /// ran. Absent while it stands.
    gone_since: Option<Instant>,
    /// Whether the notification for this stretch without a connection has
    /// gone out.
    lost_told: bool,
    /// The last tick, to see a sleep in the gap after it.
    last_tick: Option<Instant>,
}

impl Occasions {
    /// Takes in whether there is an emergency - the rule holds at least one
    /// output (`standing::emergency_holds`, ADR-0139); true when one has
    /// just begun.
    ///
    /// Only to be called while connected: without a connection nothing is
    /// known about the rule, and what was last known stays.
    pub(crate) fn emergency(&mut self, holds: bool) -> bool {
        let took_hold = holds && !self.emergency;
        self.emergency = holds;
        took_hold
    }

    /// Takes in that the connection came, or is gone.
    ///
    /// Called by the bridge every time it tries again, so a connection that
    /// is still gone does not start the count afresh.
    pub(crate) fn connection(&mut self, connected: bool, now: Instant) {
        if connected {
            self.ever_connected = true;
            self.gone_since = None;
            self.lost_told = false;
        } else if self.ever_connected && self.gone_since.is_none() {
            self.gone_since = Some(now);
        }
    }

    /// One tick; true when the lost service is due to be told.
    pub(crate) fn tick(&mut self, now: Instant) -> bool {
        let slept = self
            .last_tick
            .is_some_and(|last| now.saturating_duration_since(last) > ASLEEP_AFTER);
        self.last_tick = Some(now);

        let Some(since) = self.gone_since else {
            return false;
        };
        if slept {
            self.gone_since = Some(now);
            return false;
        }
        if self.lost_told || now.saturating_duration_since(since) <= LOST_AFTER {
            return false;
        }
        self.lost_told = true;
        true
    }
}

/// Which high alarms have been told, so that none is told twice (ADR-0114).
///
/// # Bounded by the service's list
///
/// A number leaves the set as soon as the status no longer lists it, and it
/// cannot come back: the service never gives a number twice while it runs,
/// an alarm that is gone was acknowledged and over, and one that returns
/// after that is raised under a new number (`crates/hwcockpitd/src/alarms.rs`,
/// `raise`; ADR-0105, lifecycle). So the set holds at most what the list
/// holds.
///
/// # A service that started again
///
/// Numbers count from one again in every run of the service. A restarted
/// service whose first alarm has the number of one told before would
/// otherwise go untold. The run is recognised by when it started - now less
/// its uptime - and a different start empties the set. The window's
/// `Instant` and the service's are the same clock on one machine, so a sleep
/// in between moves neither start.
#[derive(Debug, Default)]
pub(crate) struct Announced {
    /// When the run whose numbers these are started, as last reckoned.
    run: Option<Instant>,
    /// The numbers told, of alarms the service still lists.
    numbers: Vec<u64>,
}

impl Announced {
    /// Takes in the status's alarm list and its uptime; returns the alarms to
    /// be told now, in the list's order, each once.
    ///
    /// A high alarm is told when it is first seen raised and not
    /// acknowledged - also one raised before this process started or
    /// connected, as an emergency is
    /// (`a_window_that_connects_during_an_emergency_tells_it`). One somebody
    /// has acknowledged already has been seen, and one that is over is no
    /// longer the occasion.
    pub(crate) fn raised<'a>(
        &mut self,
        alarms: &'a [Alarm],
        uptime: Duration,
        now: Instant,
    ) -> Vec<&'a Alarm> {
        if let Some(started) = now.checked_sub(uptime) {
            let again = self.run.is_some_and(|known| {
                known
                    .max(started)
                    .saturating_duration_since(known.min(started))
                    > SAME_RUN
            });
            if again {
                self.numbers.clear();
            }
            self.run = Some(started);
        }
        self.numbers
            .retain(|number| alarms.iter().any(|alarm| alarm.id == *number));

        let mut due = Vec::new();
        for alarm in alarms {
            let told = matches!(Urgent::of(alarm), Some(urgent) if urgent != Urgent::Emergency);
            if told && alarm.state == "active_unacknowledged" && !self.numbers.contains(&alarm.id) {
                self.numbers.push(alarm.id);
                due.push(alarm);
            }
        }
        due
    }
}

/// What a high alarm's notification says under its title: the output's name
/// as the layout names it (the sensor's, for a rule that lost it), and what
/// to do.
///
/// Nothing for an alarm that is not told this way: a medium one, and the
/// emergency's, which has its own notification. Without a name - a layout not
/// yet read, or a source it does not hold - the sentence stands alone; an
/// identifier is not a name anybody reads.
pub(crate) fn alarm_body(
    alarm: &Alarm,
    layout: Option<&Layout>,
    host: &Host,
) -> Option<(Urgent, String)> {
    let urgent = Urgent::of(alarm)?;
    let words = urgent.words(host)?;
    let name = alarm.source.as_deref().and_then(|source| {
        let layout = layout?;
        layout
            .controls
            .iter()
            .find(|control| control.id == source)
            .map(|control| control.name.as_str())
            .or_else(|| {
                layout
                    .sensors
                    .iter()
                    .find(|sensor| sensor.id == source)
                    .map(|sensor| sensor.name.as_str())
            })
    });
    let body = match name {
        Some(name) => format!("{name}: {}", words.action),
        None => words.action.to_owned(),
    };
    Some((urgent, body))
}

/// A temperature as the tray says it, on the tooltip and in a notification:
/// whole, in the unit chosen, with its symbol - "96 °C", "203 °F". Carried in
/// °C, converted only here.
pub(crate) fn whole_temperature(speech: &Speech, celsius: f64) -> String {
    let locale = speech.locale();
    format!(
        "{} {}",
        locale.to_shown(celsius).round() + 0.0,
        locale.temperature_symbol()
    )
}

/// What the emergency's notification says under its title
/// (`Host::emergency_title`): the rule's source and its temperature.
///
/// The warmest of the sources the rule watches (`system.info`, `emergency`),
/// because that is the one that reached the threshold - the rule takes hold
/// when any of them does (ADR-0020); the band over every page names the same
/// one (`warmest` in `emergency.rs`). Named as the layout names it,
/// measured as the frame has it, and said in the language and the unit
/// `speech` names. Where the rule's source is not known - an older service,
/// or a layout without it - a sentence stands instead: that the rule has
/// taken over.
///
/// One title and one such sentence since ADR-0139. For a day, 2026-10-12,
/// both were worded by whether HardwareCockpit regulates any output (ADR-0138): a
/// second title said the BIOS has the fans, and a second sentence only that
/// a temperature limit was exceeded, for a rule that had taken hold on a
/// machine where it holds nothing. No notification is sent for that any
/// more, so nothing reaches those words, and they are gone.
pub(crate) fn emergency_body(
    info: Option<&SystemInfo>,
    status: Option<&SystemStatus>,
    layout: Option<&Layout>,
    frame: Option<&Frame>,
    speech: &Speech,
) -> String {
    let words = speech.host();
    let no_source = words.emergency_no_source;
    // The processor's rule, or the devices' own that hold while it does not
    // (ADR-0253): the same sources the band names (`tripping`).
    let sources = crate::emergency::tripping(info, status);
    let Some(layout) = layout.filter(|_| !sources.is_empty()) else {
        return no_source.to_owned();
    };
    let reading = |index: usize| {
        frame
            .filter(|frame| frame.layout == layout.layout)
            .and_then(|frame| frame.s.get(index).copied().flatten())
    };
    match crate::emergency::warmest(&sources, layout, reading).map(|(name, value, _)| (name, value))
    {
        Some((name, Some(value))) => format!(
            "{}: {name}, {}",
            words.trigger,
            whole_temperature(speech, value)
        ),
        Some((name, None)) => format!("{}: {name}", words.trigger),
        None => no_source.to_owned(),
    }
}

/// Which occasion a notification is for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Occasion {
    /// An emergency began: the emergency rule took hold of at least one
    /// output (ADR-0139).
    Emergency,
    /// The connection has been gone for more than [`LOST_AFTER`].
    Lost,
    /// The service raised a high alarm (ADR-0114). Titled with the alarm's
    /// words, behind the emergency's switch.
    Alarm(Urgent),
}

impl Occasion {
    /// How its notification asks to be noticed (ADR-0245): heard and long for
    /// the emergency and a high alarm, which mean the machine is not protected
    /// as configured; short and silent for the lost service.
    pub(crate) fn urgency(self) -> Urgency {
        match self {
            Self::Emergency | Self::Alarm(_) => Urgency::Urgent,
            Self::Lost => Urgency::Quiet,
        }
    }

    /// Where a press on its notification leads (ADR-0245).
    pub(crate) fn press(self) -> Press {
        match self {
            Self::Emergency | Self::Alarm(_) => Press::Alarms,
            Self::Lost => Press::Events,
        }
    }
}

/// Where a press on a notification leads, on screen or in the notification
/// centre.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Press {
    /// The header's list of alarms, opened, while an alarm is open; the Events
    /// page once none is (ADR-0245): the emergency's and a high alarm's.
    Alarms,
    /// The Events page (ADR-0106): the lost service's.
    Events,
}

impl Press {
    /// What a toast carries for it as its `launch`, and what Windows hands
    /// back for a press on it in the notification centre.
    pub(crate) fn launch(self) -> &'static str {
        match self {
            Self::Alarms => "alarms",
            Self::Events => "events",
        }
    }

    /// The press a toast's `launch` names; none for one this build does not
    /// know - a hint carries none, and a press on it asks for nothing.
    pub(crate) fn from_launch(launch: &str) -> Option<Self> {
        [Self::Alarms, Self::Events]
            .into_iter()
            .find(|press| press.launch() == launch)
    }

    /// The event a process Windows started for a press sets in the running
    /// HardwareCockpit (`hwcockpit_platform::instance`).
    pub(crate) fn signal(self) -> Signal {
        match self {
            Self::Alarms => Signal::Alarms,
            Self::Events => Signal::Events,
        }
    }

    /// The press behind such an event; none for the instance's other
    /// signals.
    pub(crate) fn of_signal(signal: Signal) -> Option<Self> {
        match signal {
            Signal::Alarms => Some(Self::Alarms),
            Signal::Events => Some(Self::Events),
            Signal::Show | Signal::Hide => None,
        }
    }
}

/// What shows a notification: Windows ([`Toasts`]), or the made-up
/// service's recorder (`mock/notices.rs`).
pub(crate) trait Notifier: Send + Sync + std::fmt::Debug {
    /// Hands over what is no occasion of ADR-0106, without asking any switch:
    /// the hint on the first close, that the window cannot be drawn, what the
    /// last run left, what the tray's hand-over came to (ADR-0244). Short and
    /// silent, and a press on it asks for nothing.
    ///
    /// `Ok` means handed over, not seen: notifications switched off for
    /// HardwareCockpit in Windows, or held back while somebody does not want to be
    /// disturbed, cannot be told from one that was seen.
    ///
    /// # Errors
    ///
    /// Why it could not be handed over, in words for the log.
    fn hint(&self, title: &str, body: &str) -> Result<(), String>;

    /// Hands one occasion's notification over, without asking any switch:
    /// heard or not as [`Occasion::urgency`] says, a press on it leading
    /// where [`Occasion::press`] says. As [`Notifier::hint`] by default, for
    /// a double that shows nothing to hear or press.
    ///
    /// # Errors
    ///
    /// Why it could not be handed over, in words for the log.
    fn show(&self, occasion: Occasion, title: &str, body: &str) -> Result<(), String> {
        let _ = occasion;
        self.hint(title, body)
    }

    /// Has a press on every occasion's notification handed over from now on
    /// call `pressed` with where it leads, from whatever thread reports it.
    /// Set once; a second call is not heard. Nothing by default, for a
    /// double that shows nothing to press.
    fn when_pressed(&self, pressed: Pressed) {
        drop(pressed);
    }
}

/// What a press on a notification does: the event loop is woken with where
/// it leads (`UserEvent::Pressed` in `app.rs`).
pub(crate) type Pressed = Arc<dyn Fn(Press) + Send + Sync>;

/// Windows' notifications (`hwcockpit_platform::desktop::toast`).
#[derive(Default)]
pub(crate) struct Toasts {
    /// What a press on one does, once the loop has said it.
    pressed: OnceLock<Pressed>,
}

impl std::fmt::Debug for Toasts {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("Toasts")
            .field("listening", &self.pressed.get().is_some())
            .finish()
    }
}

impl Notifier for Toasts {
    /// Shown on a thread of its own: the window does not wait for Windows.
    /// Its one refusal here is not finding this program's own file - which
    /// decides the name it is shown under ([`app_id_for`]); what Windows
    /// says after that goes to the log.
    fn hint(&self, title: &str, body: &str) -> Result<(), String> {
        Self::hand_over(title, body, Urgency::Quiet, None)
    }

    /// As [`Toasts::hint`], heard or not as the occasion is, and carrying
    /// where a press leads - for a press on screen and for one in the
    /// notification centre.
    fn show(&self, occasion: Occasion, title: &str, body: &str) -> Result<(), String> {
        let press = occasion.press();
        let pressed = self.pressed.get().cloned();
        let then: Arc<dyn Fn() + Send + Sync> = Arc::new(move || {
            if let Some(pressed) = &pressed {
                pressed(press);
            }
        });
        Self::hand_over(title, body, occasion.urgency(), Some((press, then)))
    }

    fn when_pressed(&self, pressed: Pressed) {
        let _ = self.pressed.set(pressed);
    }
}

impl Toasts {
    /// Shows one on a thread of its own: carrying where a press leads, a
    /// press on screen calling what goes with it, where it leads anywhere.
    fn hand_over(
        title: &str,
        body: &str,
        urgency: Urgency,
        press: Option<(Press, Arc<dyn Fn() + Send + Sync>)>,
    ) -> Result<(), String> {
        let executable = std::env::current_exe().map_err(|error| error.to_string())?;
        let app_id = executable.parent().map_or(APP_ID, app_id_for).to_owned();
        let (title, body) = (title.to_owned(), body.to_owned());
        std::thread::Builder::new()
            .name("hwcockpit-ui-notification".to_owned())
            .spawn(move || {
                let (launch, then) =
                    press.map_or(("", None), |(press, then)| (press.launch(), Some(then)));
                let toast = Toast {
                    title: &title,
                    body: &body,
                    urgency,
                    launch,
                };
                let pressed = move || {
                    if let Some(then) = &then {
                        then();
                    }
                };
                if let Err(problem) =
                    hwcockpit_platform::desktop::toast::show(&app_id, &toast, pressed)
                {
                    tracing::warn!(problem = %problem, "Windows did not take the notification");
                }
            })
            .map(drop)
            .map_err(|error| error.to_string())
    }
}

/// The toast an occasion's notification is handed to Windows as: heard or
/// not as [`Occasion::urgency`] says, carrying [`Occasion::press`].
#[cfg(test)]
fn toast_of<'a>(occasion: Occasion, title: &'a str, body: &'a str) -> Toast<'a> {
    Toast {
        title,
        body,
        urgency: occasion.urgency(),
        launch: occasion.press().launch(),
    }
}

/// The name the toasts of a program in this folder go out under: the
/// program's identifier, except from a folder of a development build, which
/// no shortcut names - Windows PowerShell's there, by the folder's end.
pub(crate) fn app_id_for(folder: &Path) -> &'static str {
    let folder = folder.to_string_lossy();
    let built = [r"\target\debug", r"\target\release"]
        .iter()
        .any(|end| folder.ends_with(end));
    if built {
        hwcockpit_platform::desktop::toast::POWERSHELL
    } else {
        APP_ID
    }
}

/// The two switches as `ui.json` holds them now (ADR-0106).
///
/// Read from the file each time rather than kept: the occasions are rare,
/// and a switch turned off a moment ago in the window is off now.
pub(crate) fn stored_switches() -> Notifications {
    preferences::load().notifications()
}

/// Shows a notification, if its switch in `wanted` is on - the switches as
/// [`stored_switches`] read them a moment ago.
///
/// Windows' own settings - do not disturb, notifications per program - apply
/// on top and are none of this program's business. The title is in the
/// language the program speaks now (`words.rs`, `current`).
pub(crate) fn send(notifier: &dyn Notifier, wanted: Notifications, occasion: Occasion, body: &str) {
    let words = words::current().host();
    let (on, title) = match occasion {
        Occasion::Emergency => (wanted.emergency, words.emergency_title),
        Occasion::Lost => (wanted.service_lost, words.lost_title),
        Occasion::Alarm(urgent) => (wanted.emergency, urgent.word(words, false)),
    };
    if !on {
        tracing::info!(?occasion, "a notification is switched off");
        return;
    }
    match notifier.show(occasion, title, body) {
        Ok(()) => tracing::info!(?occasion, "notified"),
        Err(problem) => {
            tracing::warn!(?occasion, problem = %problem, "a notification could not be shown");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::words::locale::Locale;
    use hwcockpit_ipc::{ControlInfo, EmergencyInfo, SensorInfo};

    /// German in °C, which every test below reads unless it says otherwise.
    fn german() -> Speech {
        Speech::new(Locale::restore(Some("de"), None, "de-DE"))
    }

    /// English in °C, for the tests that read both tables.
    fn english() -> Speech {
        Speech::new(Locale::restore(Some("en"), None, "de-DE"))
    }

    fn at(start: Instant, seconds: u64) -> Instant {
        start + Duration::from_secs(seconds)
    }

    /// Ticks once a second from `from` to `to`, both included, and returns
    /// the seconds at which the lost service was due.
    fn ticks(occasions: &mut Occasions, start: Instant, from: u64, to: u64) -> Vec<u64> {
        (from..=to)
            .filter(|second| occasions.tick(at(start, *second)))
            .collect()
    }

    #[test]
    fn an_emergency_is_told_once_when_it_takes_hold() {
        let mut occasions = Occasions::default();
        assert!(!occasions.emergency(false));
        assert!(occasions.emergency(true), "it took hold");
        assert!(!occasions.emergency(true), "none while it holds");
        assert!(!occasions.emergency(true));
        assert!(!occasions.emergency(false), "none when it lets go");
        assert!(
            occasions.emergency(true),
            "a second emergency is told again"
        );
    }

    #[test]
    fn a_window_that_connects_during_an_emergency_tells_it() {
        // The process started, or came back, while the rule held: from where
        // it stands the rule has taken hold, and nobody has been told.
        let mut occasions = Occasions::default();
        assert!(occasions.emergency(true));
    }

    #[test]
    fn the_lost_service_is_told_after_ten_seconds_and_once() {
        let start = Instant::now();
        let mut occasions = Occasions::default();
        occasions.connection(true, start);
        assert_eq!(ticks(&mut occasions, start, 0, 3), [] as [u64; 0]);

        occasions.connection(false, at(start, 3));
        // The bridge says so again on every attempt; that is no new loss.
        occasions.connection(false, at(start, 6));
        occasions.connection(false, at(start, 9));
        assert_eq!(
            ticks(&mut occasions, start, 4, 30),
            [14],
            "once, the first tick more than ten seconds after it went"
        );
    }

    #[test]
    fn a_short_restart_is_not_told() {
        let start = Instant::now();
        let mut occasions = Occasions::default();
        occasions.connection(true, start);
        occasions.connection(false, at(start, 2));
        assert_eq!(ticks(&mut occasions, start, 0, 9), [] as [u64; 0]);
        occasions.connection(true, at(start, 10));
        assert!(
            ticks(&mut occasions, start, 10, 40).is_empty(),
            "back within ten seconds"
        );
    }

    #[test]
    fn a_service_lost_again_is_told_again() {
        let start = Instant::now();
        let mut occasions = Occasions::default();
        occasions.connection(true, start);
        occasions.connection(false, at(start, 1));
        assert_eq!(ticks(&mut occasions, start, 0, 20), [12]);
        occasions.connection(true, at(start, 21));
        occasions.connection(false, at(start, 25));
        assert_eq!(ticks(&mut occasions, start, 21, 50), [36]);
    }

    #[test]
    fn a_service_that_was_never_there_is_not_told_as_lost() {
        let start = Instant::now();
        let mut occasions = Occasions::default();
        occasions.connection(false, start);
        occasions.connection(false, at(start, 2));
        assert_eq!(ticks(&mut occasions, start, 0, 60), [] as [u64; 0]);
    }

    #[test]
    fn a_sleep_does_not_count_as_time_without_the_service() {
        // The connection broke going to sleep; the process stopped with the
        // machine and its next tick comes hours later.
        let start = Instant::now();
        let mut occasions = Occasions::default();
        occasions.connection(true, start);
        assert_eq!(ticks(&mut occasions, start, 0, 5), [] as [u64; 0]);
        occasions.connection(false, at(start, 5));
        assert_eq!(ticks(&mut occasions, start, 6, 7), [] as [u64; 0]);

        let woke = 8 * 3600;
        assert!(
            !occasions.tick(at(start, woke)),
            "the first tick after waking"
        );
        // The service is back three seconds after waking.
        assert_eq!(
            ticks(&mut occasions, start, woke + 1, woke + 3),
            [] as [u64; 0]
        );
        occasions.connection(true, at(start, woke + 3));
        assert_eq!(
            ticks(&mut occasions, start, woke + 4, woke + 60),
            [] as [u64; 0]
        );
    }

    #[test]
    fn a_service_still_gone_after_waking_is_told_ten_seconds_later() {
        let start = Instant::now();
        let mut occasions = Occasions::default();
        occasions.connection(true, start);
        occasions.connection(false, at(start, 1));
        assert_eq!(ticks(&mut occasions, start, 1, 4), [] as [u64; 0]);

        let woke = 3600;
        assert_eq!(
            ticks(&mut occasions, start, woke, woke + 30),
            [woke + 11],
            "counted from waking, not from before the sleep"
        );
    }

    fn sensor(id: &str, name: &str) -> SensorInfo {
        SensorInfo {
            wiring: None,
            id: id.to_owned(),
            trust: None,
            kind: "temperature".to_owned(),
            name: name.to_owned(),
        }
    }

    fn layout() -> Layout {
        Layout {
            layout: 2,
            sensors: vec![
                sensor("lpc/x/temp/0", "SYSTIN"),
                sensor("cpu/0/temp/package", "CPU-Paket"),
                sensor("cpu/0/temp/core/0", "Kern 0"),
            ],
            controls: vec![],
        }
    }

    fn info(sources: &[&str]) -> SystemInfo {
        let mut info: SystemInfo = serde_json::from_value(serde_json::json!({
            "service": "0.1.0",
            "protocol": hwcockpit_ipc::PROTOCOL_VERSION,
            "driver": { "usable": true },
            "chips": [],
            "warnings": []
        }))
        .expect("an info");
        info.emergency = Some(EmergencyInfo {
            sources: sources.iter().map(|source| (*source).to_owned()).collect(),
            enter_celsius: 92.0,
            exit_celsius: 85.0,
            hold_s: 10.0,
            basis: "throttle".to_owned(),
            by_itself: None,
            bounds: None,
        });
        info
    }

    fn frame(values: Vec<Option<f64>>) -> Frame {
        Frame {
            seq: 1,
            t: 0,
            layout: 2,
            s: values,
            c: vec![],
            q: vec![],
            h: vec![],
        }
    }

    #[test]
    fn the_body_names_the_warmest_source_and_its_temperature() {
        let body = emergency_body(
            Some(&info(&["cpu/0/temp/package", "cpu/0/temp/core/0"])),
            None,
            Some(&layout()),
            Some(&frame(vec![Some(99.0), Some(93.4), Some(95.6)])),
            &german(),
        );
        // SYSTIN is the warmest of all and not a source: it is not named.
        assert_eq!(body, "Auslöser: Kern 0, 96 °C");
    }

    #[test]
    fn a_source_without_a_reading_is_named_without_a_number() {
        let body = emergency_body(
            Some(&info(&["cpu/0/temp/package"])),
            None,
            Some(&layout()),
            Some(&frame(vec![Some(40.0), None, None])),
            &german(),
        );
        assert_eq!(body, "Auslöser: CPU-Paket");
    }

    #[test]
    fn a_source_with_a_reading_wins_over_one_without() {
        let body = emergency_body(
            Some(&info(&["cpu/0/temp/package", "cpu/0/temp/core/0"])),
            None,
            Some(&layout()),
            Some(&frame(vec![None, None, Some(94.0)])),
            &german(),
        );
        assert_eq!(body, "Auslöser: Kern 0, 94 °C");
    }

    /// The temperature in the unit chosen, and only on the line.
    #[test]
    fn the_body_says_the_temperature_in_the_unit_chosen() {
        let body = emergency_body(
            Some(&info(&["cpu/0/temp/core/0"])),
            None,
            Some(&layout()),
            Some(&frame(vec![None, None, Some(95.0)])),
            &Speech::new(Locale::restore(Some("de"), Some("fahrenheit"), "de-DE")),
        );
        assert_eq!(body, "Auslöser: Kern 0, 203 °F");
    }

    /// ADR-0253: while a device's own rule holds and the processor's does
    /// not, the body names the device's temperature, as the band does.
    #[test]
    fn the_body_names_the_device_whose_own_rule_holds() {
        let mut described = info(&["cpu/0/temp/package"]);
        described.emergency_devices = vec![
            serde_json::from_value(serde_json::json!({
                "source": "lpc/x/temp/0", "device": "graphics", "name": "Card",
                "enter_celsius": 83.0, "exit_celsius": 73.0, "hold_s": 10.0,
                "basis": "throttle",
            }))
            .expect("a rule"),
        ];
        let status: SystemStatus = serde_json::from_value(serde_json::json!({
            "regulating": true, "emergency": true, "emergency_state": "armed",
            "emergency_controls": 2, "emergency_devices": ["lpc/x/temp/0"],
            "uptime_s": 1, "cycles": 1,
        }))
        .expect("a status");
        let body = emergency_body(
            Some(&described),
            Some(&status),
            Some(&layout()),
            Some(&frame(vec![Some(88.6), Some(60.0), Some(61.0)])),
            &german(),
        );
        assert_eq!(body, "Auslöser: SYSTIN, 89 °C");
    }

    #[test]
    fn without_a_known_source_the_rule_is_named_instead() {
        assert_eq!(
            emergency_body(None, None, Some(&layout()), None, &german()),
            "Die Notfallregel hat übernommen."
        );
        assert_eq!(
            emergency_body(
                Some(&info(&["gone/sensor"])),
                None,
                Some(&layout()),
                None,
                &german()
            ),
            "Die Notfallregel hat übernommen."
        );
        assert_eq!(
            emergency_body(None, None, None, None, &english()),
            "The emergency rule has taken over."
        );
    }

    /// One title, on every machine that is notified at all (ADR-0139): an
    /// emergency holds outputs, and the title says which fans - the regulated
    /// ones, not all of them (ADR-0028) - and where: at full, or back with
    /// their device (ADR-0175).
    #[test]
    fn the_title_says_the_regulated_fans_are_at_full() {
        assert_eq!(
            german().host().emergency_title,
            "Notfall: alle geregelten Lüfter auf 100 % oder zurück bei ihrem Gerät"
        );
        assert_eq!(
            english().host().emergency_title,
            "Emergency: all controlled fans at 100 % or back with their device"
        );
    }

    #[test]
    fn the_source_is_named_in_the_language_chosen() {
        let body = emergency_body(
            Some(&info(&["cpu/0/temp/package"])),
            None,
            Some(&layout()),
            Some(&frame(vec![None, Some(97.0), None])),
            &english(),
        );
        assert_eq!(body, "Trigger: CPU-Paket, 97 °C");
    }

    #[test]
    fn a_frame_of_another_layout_gives_no_number() {
        let mut other = frame(vec![None, Some(97.0), None]);
        other.layout = 3;
        let body = emergency_body(
            Some(&info(&["cpu/0/temp/package"])),
            None,
            Some(&layout()),
            Some(&other),
            &german(),
        );
        assert_eq!(body, "Auslöser: CPU-Paket");
    }

    /// A status as a service of this build writes it (ADR-0139): the rule's
    /// state, and how many outputs it holds at 100 %.
    fn status(state: &str, controls: u32) -> SystemStatus {
        SystemStatus {
            regulating: controls > 0,
            holding: (controls == 0).then(|| "nothing_assigned".to_owned()),
            emergency: controls > 0,
            emergency_state: state.to_owned(),
            emergency_controls: Some(controls),
            emergency_devices: Vec::new(),
            uptime_s: 60,
            cycles: 60,
            active_profile: None,
            config_sealed: None,
            config_too_new: None,
            busy: vec![],
            unchecked: Vec::new(),
            uncheckable: Vec::new(),
            awaiting_consent: Vec::new(),
            unproven: Vec::new(),
            frozen: Vec::new(),
            undriveable: Vec::new(),
            all_full: false,
            alarms: vec![],
            process_memory_bytes: None,
        }
    }

    /// A frame of one output, with this duty for this reason.
    fn output(duty: Option<f32>, why: &str) -> Frame {
        Frame {
            c: vec![(duty, why.to_owned())],
            ..frame(vec![])
        }
    }

    /// ADR-0139, both cases as the process is handed them, frame by frame: a
    /// rule that holds with nothing to move is never told, however often it
    /// takes hold; one that holds an output is told once, as before.
    #[test]
    fn a_rule_with_nothing_to_move_is_not_told_and_an_emergency_is() {
        use crate::standing::emergency_holds;

        let with_the_bios = output(None, "hardware");
        let mut occasions = Occasions::default();
        // Three times at the rule's threshold and back, nothing regulated.
        for _ in 0..3 {
            for state in ["active", "active", "armed"] {
                let quiet = status(state, 0);
                assert!(
                    !occasions.emergency(emergency_holds(Some(&quiet), Some(&with_the_bios))),
                    "{state}"
                );
            }
        }

        // The same heat on a machine that regulates: told once.
        let held = output(Some(100.0), "emergency");
        let loud = status("active", 1);
        assert!(occasions.emergency(emergency_holds(Some(&loud), Some(&held))));
        assert!(!occasions.emergency(emergency_holds(Some(&loud), Some(&held))));
    }

    /// ADR-0139: everything handed to the BIOS while the rule holds ends the
    /// emergency for the process, and an output regulated again while it still
    /// holds begins one that is told.
    #[test]
    fn an_emergency_that_ends_and_begins_while_the_rule_holds_is_told_again() {
        use crate::standing::emergency_holds;

        let held = output(Some(100.0), "emergency");
        let with_the_bios = output(None, "hardware");
        let mut occasions = Occasions::default();
        assert!(occasions.emergency(emergency_holds(Some(&status("active", 1)), Some(&held))));
        assert!(!occasions.emergency(emergency_holds(
            Some(&status("active", 0)),
            Some(&with_the_bios)
        )));
        // Seen in the frame first: the status is up to three seconds behind.
        assert!(occasions.emergency(emergency_holds(Some(&status("active", 0)), Some(&held))));
    }

    fn alarm(id: u64, code: &str, priority: &str, state: &str) -> Alarm {
        Alarm {
            id,
            code: code.to_owned(),
            priority: priority.to_owned(),
            state: state.to_owned(),
            since: 1_000 * id,
            cleared: None,
            source: Some("lpc/x/control/1".to_owned()),
            duty: Some(60.0),
            start: Some(40.0),
            held_s: Some(20.0),
            unreturned: false,
            unreached: false,
        }
    }

    fn ids(due: &[&Alarm]) -> Vec<u64> {
        due.iter().map(|alarm| alarm.id).collect()
    }

    /// One notification per number (ADR-0114): raised, held, acknowledged,
    /// cleared - told once, at the first.
    #[test]
    fn a_high_alarm_is_told_once_when_it_is_raised() {
        let start = Instant::now();
        let up = |seconds: u64| Duration::from_secs(seconds);
        let mut announced = Announced::default();
        assert_eq!(
            announced.raised(&[], up(10), at(start, 10)),
            [] as [&Alarm; 0]
        );

        let raised = [alarm(1, "pump_stopped", "high", "active_unacknowledged")];
        assert_eq!(ids(&announced.raised(&raised, up(13), at(start, 13))), [1]);
        assert!(
            announced.raised(&raised, up(16), at(start, 16)).is_empty(),
            "none while it holds"
        );

        let seen = [alarm(1, "pump_stopped", "high", "active_acknowledged")];
        assert!(
            announced.raised(&seen, up(19), at(start, 19)).is_empty(),
            "none when it is acknowledged"
        );
    }

    #[test]
    fn a_cleared_alarm_is_not_told_and_one_back_under_its_number_neither() {
        let start = Instant::now();
        let up = Duration::from_secs;
        let mut announced = Announced::default();
        let raised = [alarm(4, "fan_stopped", "high", "active_unacknowledged")];
        let over = [alarm(4, "fan_stopped", "high", "cleared_unacknowledged")];
        assert_eq!(ids(&announced.raised(&raised, up(10), at(start, 10))), [4]);
        assert!(
            announced.raised(&over, up(13), at(start, 13)).is_empty(),
            "none when it clears"
        );
        assert!(
            announced.raised(&raised, up(16), at(start, 16)).is_empty(),
            "the same alarm, active again (ADR-0105)"
        );
    }

    /// Over before this process saw it: the tray shows it red, and nobody is
    /// interrupted for something that is no longer so.
    #[test]
    fn an_alarm_first_seen_cleared_is_not_told_until_it_is_raised_again() {
        let start = Instant::now();
        let up = Duration::from_secs;
        let mut announced = Announced::default();
        let over = [alarm(2, "pump_stopped", "high", "cleared_unacknowledged")];
        assert_eq!(
            announced.raised(&over, up(10), at(start, 10)),
            [] as [&Alarm; 0]
        );
        let again = [alarm(2, "pump_stopped", "high", "active_unacknowledged")];
        assert_eq!(ids(&announced.raised(&again, up(13), at(start, 13))), [2]);
    }

    #[test]
    fn medium_alarms_the_emergency_and_acknowledged_ones_are_not_told() {
        let start = Instant::now();
        let mut announced = Announced::default();
        let list = [
            alarm(1, "fan_stopped", "medium", "active_unacknowledged"),
            alarm(2, "sensor_failed", "medium", "active_unacknowledged"),
            alarm(3, "foreign_writer", "medium", "active_unacknowledged"),
            alarm(4, "emergency", "high", "active_unacknowledged"),
            alarm(5, "emergency_source_lost", "high", "active_acknowledged"),
            alarm(6, "emergency_source_lost", "high", "active_unacknowledged"),
            alarm(7, "a_later_alarm", "high", "active_unacknowledged"),
        ];
        assert_eq!(
            ids(&announced.raised(&list, Duration::from_secs(60), at(start, 60))),
            [6, 7]
        );
    }

    /// The set keeps what the list keeps, and no more.
    #[test]
    fn a_number_the_list_no_longer_holds_is_forgotten() {
        let start = Instant::now();
        let up = Duration::from_secs;
        let mut announced = Announced::default();
        let raised = [alarm(1, "pump_stopped", "high", "active_unacknowledged")];
        announced.raised(&raised, up(10), at(start, 10));
        assert_eq!(announced.numbers, [1]);
        announced.raised(&[], up(13), at(start, 13));
        assert_eq!(announced.numbers, [] as [u64; 0]);
    }

    /// A broken connection to the same run is not a new alarm: the uptime has
    /// gone on with the clock, and nothing is told twice.
    #[test]
    fn a_connection_back_to_the_same_run_tells_nothing_again() {
        let start = Instant::now();
        let up = Duration::from_secs;
        let mut announced = Announced::default();
        let raised = [alarm(1, "pump_stopped", "high", "active_unacknowledged")];
        assert_eq!(
            ids(&announced.raised(&raised, up(100), at(start, 100))),
            [1]
        );
        // Thirty seconds without a connection, and the status read again.
        assert_eq!(
            announced.raised(&raised, up(131), at(start, 130)),
            [] as [&Alarm; 0]
        );
    }

    /// A restarted service counts from one again: its first alarm is told
    /// even where an alarm of the last run had its number.
    #[test]
    fn a_service_started_again_has_its_numbers_told_afresh() {
        let start = Instant::now();
        let up = Duration::from_secs;
        let mut announced = Announced::default();
        let before = [alarm(1, "pump_stopped", "high", "active_unacknowledged")];
        assert_eq!(
            ids(&announced.raised(&before, up(500), at(start, 500))),
            [1]
        );
        // Restarted at second 600 and read at 640, its pump alarm number 1.
        let after = [alarm(1, "fan_stopped", "high", "active_unacknowledged")];
        assert_eq!(ids(&announced.raised(&after, up(40), at(start, 640))), [1]);
    }

    fn named_layout() -> Layout {
        let mut layout = layout();
        layout.controls = vec![ControlInfo {
            id: "lpc/x/control/1".to_owned(),
            name: "AIO-Pumpe".to_owned(),
            min_duty: 20.0,
            supports_zero: false,
            stopping_needs_release: false,
            no_firmware_automatic: false,
            writable: true,
            trust: None,
            writing: None,
            tachometer: None,
        }];
        layout
    }

    #[test]
    fn the_alarm_body_names_the_output_and_says_what_to_do() {
        let host = german().host();
        let pump = alarm(1, "pump_stopped", "high", "active_unacknowledged");
        let (urgent, body) = alarm_body(&pump, Some(&named_layout()), host).expect("a high alarm");
        assert_eq!(urgent, Urgent::PumpStopped);
        assert_eq!(urgent.word(host, false), "Pumpe steht still");
        // That the other fans run at full meanwhile, and why, before what to do
        // (ADR-0255).
        assert_eq!(
            body,
            "AIO-Pumpe: Bis die Pumpe wieder dreht, laufen alle geregelten Lüfter mit 100 %, damit die übrigen so viel Wärme abführen wie möglich. Prüfe Stromversorgung und Kabel der Pumpe – ohne Pumpe wird die Wärme nicht abgeführt."
        );
    }

    /// The rule's alarm is about a sensor, and is named as the layout names
    /// that.
    #[test]
    fn a_lost_source_is_named_as_its_sensor() {
        let mut lost = alarm(2, "emergency_source_lost", "high", "active_unacknowledged");
        lost.source = Some("cpu/0/temp/package".to_owned());
        let (_, body) =
            alarm_body(&lost, Some(&named_layout()), german().host()).expect("a high alarm");
        assert!(body.starts_with("CPU-Paket: "), "{body}");
    }

    /// ADR-0220: a held bus is told as a high alarm, in its own words. Its
    /// source is a backend's prefix, which no layout names, so the sentence
    /// stands alone.
    #[test]
    fn a_held_bus_is_told_in_its_own_words() {
        let start = Instant::now();
        let mut announced = Announced::default();
        let mut held = alarm(1, "bus_held", "high", "active_unacknowledged");
        held.source = Some("lpc/nct6798d".to_owned());
        let list = [held];
        assert_eq!(
            ids(&announced.raised(&list, Duration::from_secs(60), at(start, 60))),
            [1]
        );
        let host = german().host();
        let (urgent, body) =
            alarm_body(&list[0], Some(&named_layout()), host).expect("a high alarm");
        assert_eq!(urgent, Urgent::BusHeld);
        assert_eq!(urgent.word(host, false), "Hardwarezugang blockiert");
        assert_eq!(body, host.bus_held.action);
    }

    /// Decided on 2026-11-18: an output given up on that nothing reached is
    /// told under the same title, and what to do claims no hand-back - in
    /// both languages; one its firmware has is told as before.
    #[test]
    fn an_output_nothing_reached_is_told_without_a_hand_back() {
        for speech in [german(), english()] {
            let host = speech.host();
            let mut given_up = alarm(3, "control_undriveable", "high", "active_unacknowledged");
            given_up.source = None;
            let (urgent, body) = alarm_body(&given_up, None, host).expect("a high alarm");
            assert_eq!(urgent, Urgent::Undriveable);
            assert_eq!(body, host.undriveable.action);

            given_up.unreached = true;
            let (urgent, body) = alarm_body(&given_up, None, host).expect("a high alarm");
            assert_eq!(urgent, Urgent::Unreached);
            assert_eq!(urgent.word(host, false), host.undriveable.now);
            assert_eq!(urgent.word(host, true), host.undriveable.past);
            assert_eq!(body, host.unreached.action);
            assert_ne!(body, host.undriveable.action);
        }
    }

    #[test]
    fn without_a_name_the_sentence_stands_alone() {
        let host = german().host();
        let pump = alarm(1, "pump_stopped", "high", "active_unacknowledged");
        let (_, body) = alarm_body(&pump, None, host).expect("a high alarm");
        assert_eq!(body, host.pump_stopped.action);
        let (_, body) = alarm_body(&pump, Some(&layout()), host).expect("a high alarm");
        assert_eq!(body, host.pump_stopped.action, "not in this layout");
    }

    #[test]
    fn a_medium_alarm_or_the_emergency_has_no_alarm_body() {
        let host = german().host();
        let layout = named_layout();
        let medium = alarm(1, "fan_stopped", "medium", "active_unacknowledged");
        assert!(alarm_body(&medium, Some(&layout), host).is_none());
        let emergency = alarm(2, "emergency", "high", "active_unacknowledged");
        assert!(alarm_body(&emergency, Some(&layout), host).is_none());
    }

    /// The name the toasts go out under, by the folder the program runs
    /// from: the identifier the installer's shortcut carries, and Windows
    /// PowerShell's from a development build.
    #[test]
    fn a_development_build_shows_its_toasts_under_powershell_s_name() {
        assert_eq!(
            app_id_for(Path::new(r"C:\Program Files\HardwareCockpit")),
            "hwcockpit.ui"
        );
        assert_eq!(
            app_id_for(Path::new(r"C:\src\hwcockpit\target\debug")),
            hwcockpit_platform::desktop::toast::POWERSHELL
        );
        assert_eq!(
            app_id_for(Path::new(r"C:\src\hwcockpit\target\release")),
            hwcockpit_platform::desktop::toast::POWERSHELL
        );
        assert_eq!(
            app_id_for(Path::new(r"C:\src\hwcockpit\target\release\deps")),
            "hwcockpit.ui",
            "the end of the folder decides, as it did"
        );
    }

    /// Each occasion behind its switch, titled in the tray's words: a high
    /// alarm behind the emergency's (ADR-0114), the lost service behind its
    /// own; nothing at all where the switch is off.
    #[test]
    fn each_occasion_goes_out_behind_its_switch_with_its_title() {
        #[derive(Debug, Default)]
        struct Kept(std::sync::Mutex<Vec<String>>);
        impl Notifier for Kept {
            fn hint(&self, title: &str, _body: &str) -> Result<(), String> {
                self.0
                    .lock()
                    .map_err(|error| error.to_string())?
                    .push(title.to_owned());
                Ok(())
            }
        }
        let both = Notifications {
            emergency: true,
            service_lost: true,
        };
        let only_lost = Notifications {
            emergency: false,
            service_lost: true,
        };
        let kept = Kept::default();
        send(&kept, only_lost, Occasion::Emergency, "b");
        send(&kept, only_lost, Occasion::Alarm(Urgent::PumpStopped), "b");
        assert!(
            kept.0.lock().expect("kept").is_empty(),
            "both behind the emergency's switch"
        );
        send(&kept, only_lost, Occasion::Lost, "b");
        send(&kept, both, Occasion::Alarm(Urgent::PumpStopped), "b");
        let titles = kept.0.lock().expect("kept").clone();
        // In the language the process speaks, which another test may have
        // changed meanwhile.
        let said = |host: &Host| [host.lost_title, host.pump_stopped.now].map(str::to_owned);
        assert!(
            titles == said(german().host()) || titles == said(english().host()),
            "{titles:?}"
        );
    }

    /// ADR-0245: the emergency and a high alarm are heard, stand long and lead
    /// to the alarms; the lost service stays short and silent and leads to the
    /// Events page - each as the toast's text Windows reads.
    #[test]
    fn each_occasion_is_heard_or_not_and_carries_where_a_press_leads() {
        use hwcockpit_platform::desktop::toast::content;

        for occasion in [
            Occasion::Emergency,
            Occasion::Alarm(Urgent::PumpStopped),
            Occasion::Alarm(Urgent::CpuFanStopped),
            Occasion::Alarm(Urgent::BusHeld),
            Occasion::Alarm(Urgent::StateUnreadable),
            Occasion::Alarm(Urgent::SourceLost),
        ] {
            assert_eq!(occasion.urgency(), Urgency::Urgent, "{occasion:?}");
            assert_eq!(occasion.press(), Press::Alarms, "{occasion:?}");
            let xml = content(&toast_of(occasion, "t", "b"));
            assert!(
                xml.starts_with("<toast duration=\"long\" launch=\"alarms\">"),
                "{xml}"
            );
            assert!(
                xml.ends_with("<audio src=\"ms-winsoundevent:Notification.Default\"/></toast>"),
                "{xml}"
            );
        }
        assert_eq!(Occasion::Lost.urgency(), Urgency::Quiet);
        assert_eq!(Occasion::Lost.press(), Press::Events);
        let xml = content(&toast_of(Occasion::Lost, "t", "b"));
        assert!(
            xml.starts_with("<toast duration=\"short\" launch=\"events\">"),
            "{xml}"
        );
        assert!(xml.ends_with("<audio silent=\"true\"/></toast>"), "{xml}");
    }

    /// What a toast carries is read back into where the press leads, and
    /// into the event a process Windows started sets in the running
    /// HardwareCockpit; a hint's empty `launch`, or one of another build, asks for
    /// nothing.
    #[test]
    fn a_press_is_read_back_from_what_the_toast_carried() {
        for press in [Press::Alarms, Press::Events] {
            assert_eq!(Press::from_launch(press.launch()), Some(press));
            assert_eq!(Press::of_signal(press.signal()), Some(press));
        }
        assert_eq!(Press::from_launch(""), None);
        assert_eq!(Press::from_launch("Alarms"), None);
        assert_eq!(Press::from_launch("open"), None);
        assert_eq!(Press::of_signal(Signal::Show), None);
        assert_eq!(Press::of_signal(Signal::Hide), None);
    }

    /// The tray's way of saying a temperature: whole, and never "-0".
    #[test]
    fn a_temperature_is_said_whole_in_the_unit_chosen() {
        assert_eq!(whole_temperature(&german(), 67.5), "68 °C");
        assert_eq!(whole_temperature(&german(), -0.2), "0 °C");
        let fahrenheit = Speech::new(Locale::restore(Some("en"), Some("fahrenheit"), "en-US"));
        assert_eq!(whole_temperature(&fahrenheit, 67.5), "154 °F");
    }
}
