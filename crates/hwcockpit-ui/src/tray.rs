// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The tray icon and its menu (F-053), in the window's own event loop.
//!
//! # Closing the window destroys it
//!
//! Not hides it: what remains is the process with its tray icon, and the
//! window, its context and its renderer with its device are gone (NF-004;
//! `App::close` in `app.rs`). A hidden window would keep its renderer and
//! its memory for as long as the machine runs. Opening from the tray builds
//! a new one (`App::open`), which is why there is exactly one place that
//! does it.
//!
//! # The tooltip is the reason the icon is worth having
//!
//! An icon that only opens a window is a shortcut. This one answers the
//! question a person actually has - how warm is it, what are the fans doing -
//! without opening anything, which is what F-053 means by core values
//! ([`tooltip`]).
//!
//! # The profile is switched here too
//!
//! "The machine is too loud" is the most common reason to reach for a fan
//! controller, and it should not cost a window (`information-architecture.md`,
//! section 5). The menu has a "Profil" submenu with a tick at the profile in
//! force. It is native: a menu needs no renderer while the window is closed
//! (NF-004), and a right-click on the icon is the quickest way to a switch.
//!
//! The tick follows the service, not the click. A click sends
//! `profiles.activate` and puts the ticks back as they were; the service's
//! `config.changed` moves them once the switch has happened - and moves them
//! just the same when somebody switched in the window or elsewhere.
//!
//! # The icon says how the machine stands
//!
//! Four images, not one (ADR-0106): the program's icon as it is while
//! everything is in order, and with a badge in the corner for a warning, an
//! emergency and a lost connection (`standing.rs` says which, and why; the
//! images come from `scripts/build-icons.ps1`). The tooltip leads with the same
//! state in words, so the colour is never all of it.
//!
//! # The hand-over says what came of it
//!
//! "Alles ans BIOS" and "Regelung wieder aufnehmen" act at once, as they do
//! from every place in the window (ADR-0244), and what came of them is said
//! in a Windows notification - the receipt, with the way back named by the
//! menu's own words, or that it did not come about and why ([`handed_notice`],
//! `App::hand_over`). Until 2026-11-13 a refusal - no connection, the right
//! "Bedienen" missing - went only to the log, and the icon's colour said
//! what the service did only to somebody who looked.
//!
//! # The first close says where the program went
//!
//! A window that closes and a program that ends look the same from the outside.
//! The first time a person closes the window, a notification says once that
//! HardwareCockpit keeps running here and how to get the window back or end it
//! ([`hint_due`], `App::after_close`). Only a person's close: a start with
//! `--minimized` builds no window to close, and `hwcockpit window hide` closes it
//! for somebody who knows already ([`Closers::command`]).
//!
//! # On the loop's thread
//!
//! The icon and its menu belong to the thread that runs the event loop. What
//! the bridge learns is worked out on its own thread (`watch.rs`) and handed
//! over as a [`Shows`]; a choice in the menu comes back as a [`Choice`] the
//! application carries out, asking the service off the loop's thread.

#![expect(
    clippy::indexing_slicing,
    reason = "indexes from before the lint; replaced by `get` and iterators when this file is next worked on"
)]
use hwcockpit_ipc::methods::{self, Nothing, Released};
use hwcockpit_ipc::{Frame, Layout};
use tray_icon::menu::{CheckMenuItem, Menu, MenuEvent, MenuItem, PredefinedMenuItem, Submenu};
use tray_icon::{Icon, TrayIcon, TrayIconBuilder};

use crate::bridge::{Chosen, Desk, Failure, FailureCode, Profiles};
use crate::notify::whole_temperature;
use crate::requests::{Reply, Requests};
use crate::standing::{Badge, Standing};
use crate::words::{Host, Speech, shared};

/// The program's icon (`scripts/build-icons.ps1`), from which the tray's
/// normal image is taken - the one window icon there is, so that the two
/// cannot drift apart.
const NORMAL_ICON: &[u8] = include_bytes!("../icons/icon.ico");

/// The tray's image while something is amiss (`scripts/build-icons.ps1`).
const WARNING_ICON: &[u8] = include_bytes!("../icons/tray-warning.ico");

/// The tray's image for an emergency - the emergency rule holding outputs at
/// 100 %, not the rule holding with nothing to move (ADR-0139) - and for a
/// high alarm nobody has acknowledged (`standing::Standing::badge`).
const EMERGENCY_ICON: &[u8] = include_bytes!("../icons/tray-emergency.ico");

/// The tray's image without a connection to the service.
const DISCONNECTED_ICON: &[u8] = include_bytes!("../icons/tray-disconnected.ico");

/// The edge of every image the tray is given, in pixels.
///
/// One size for the normal icon and the three with a badge, so that a change
/// of state changes the badge and not how sharp the icon is drawn. Sixteen is
/// what the state images are made at (`scripts/build-icons.ps1`) and what
/// the tray shows at 100 %; on a screen scaled higher Windows enlarges all
/// four alike.
const TRAY_PIXELS: u32 = 16;

/// The menu's entries, by the identifier their choice comes back with.
const READINGS: &str = "readings";
const OPEN: &str = "open";
const PROFILES: &str = "profiles";
const RELEASE: &str = "release";
const RESUME: &str = "resume";
const AUTOSTART: &str = "autostart";
const QUIT: &str = "quit";

/// The prefix of a profile's menu entry; the profile's identifier follows.
const PROFILE_ENTRY: &str = "profile:";

/// The method that hands every output to the BIOS, or takes them back
/// (ADR-0037), by its name: what the tests hold the questions to.
///
/// One place for both callers - the window's command (`handover.rs`,
/// [`ask_handover`]) and the tray menu ([`call_handover`]) - so the two can
/// never ask for different things under the same words.
#[cfg(test)]
pub(crate) const fn handover_method(released: bool) -> &'static str {
    if released {
        <methods::ControlsReleaseAll as methods::Method>::NAME
    } else {
        <methods::ControlsResume as methods::Method>::NAME
    }
}

/// Writes the hand-over down as a page's question, typed by its method
/// (ADR-0226): the window's command (`handover.rs`).
pub(crate) fn ask_handover(released: bool, requests: &mut Requests, reply: Reply) {
    if released {
        requests.ask::<methods::ControlsReleaseAll>(&Nothing {}, reply);
    } else {
        requests.ask::<methods::ControlsResume>(&Nothing {}, reply);
    }
}

/// Asks for the hand-over through the desk and waits, typed by its method
/// (ADR-0226): the tray's menu (`app.rs`).
pub(crate) fn call_handover(released: bool, desk: &Desk) -> Result<Released, Failure> {
    if released {
        desk.call::<methods::ControlsReleaseAll>(&Nothing {})
    } else {
        desk.call::<methods::ControlsResume>(&Nothing {})
    }
}

/// What a notification says after the menu asked for the hand-over
/// (ADR-0244): its title and its sentence - the receipt of the direction
/// asked for, or that it did not come about and why.
///
/// Said whether or not a window is open: the window that is open hears the
/// status change like any other, and what the menu asked is answered where
/// it was asked, which is not in the window.
pub(crate) fn handed_notice(
    released: bool,
    outcome: Result<(), FailureCode>,
    host: &Host,
) -> (&'static str, &'static str) {
    let words = &host.handed;
    match outcome {
        Ok(()) if released => (words.released, words.released_body),
        Ok(()) => (words.resumed, words.resumed_body),
        Err(code) => (
            if released {
                words.not_released
            } else {
                words.not_resumed
            },
            match code {
                FailureCode::Unauthorized => words.unauthorized,
                FailureCode::Unreachable => words.unreachable,
                FailureCode::Timeout => words.timeout,
                _ => words.refused,
            },
        ),
    }
}

/// What the "Profil" submenu shows.
///
/// A plain value, worked out apart from the menu so that what it says can be
/// tested without one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ProfileChoice {
    /// The submenu's own line: the profile in force, so the menu answers the
    /// question before anybody opens the submenu.
    pub(crate) title: String,
    /// Whether it can be opened at all.
    pub(crate) enabled: bool,
    /// One entry per profile: identifier, name, and whether it is ticked.
    pub(crate) entries: Vec<(String, String, bool)>,
}

/// The submenu's own line: the profile in force, or the bare word.
fn profile_title(profiles: &Profiles, host: &Host) -> String {
    profiles.active_name().map_or_else(
        || host.profile.to_owned(),
        |name| format!("{}: {name}", host.profile),
    )
}

/// What the submenu shows for these profiles.
///
/// Closed without somebody to switch it (no connection), without the right
/// to (`operate`), and with fewer than two profiles - one profile is not a
/// choice.
pub(crate) fn profile_choice(profiles: &Profiles, may_switch: bool, host: &Host) -> ProfileChoice {
    ProfileChoice {
        title: profile_title(profiles, host),
        enabled: may_switch && profiles.all.len() >= 2,
        entries: profiles
            .all
            .iter()
            .map(|(id, name)| {
                (
                    id.clone(),
                    name.clone(),
                    profiles.active.as_deref() == Some(id.as_str()),
                )
            })
            .collect(),
    }
}

/// What the bridge's side has worked out for the tray (`watch.rs`), handed
/// to the loop's thread.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Shows {
    /// The machine stands so: the icon's image.
    Standing(Standing),
    /// The tooltip and the menu's first line.
    Readings(String),
    /// These profiles, and whether this session may switch them.
    Profiles(Profiles, bool),
    /// Whether this session may hand the outputs over.
    MayOperate(bool),
}

/// What a choice in the menu asks the application for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Choice {
    /// Open the window, or bring the one that is open to the front.
    Open,
    /// Every output to the BIOS (`true`), or every one taken back.
    HandOver(bool),
    /// Start with Windows, or not: the tick as the click left it.
    Autostart(bool),
    /// Put this profile in force.
    Profile(String),
    /// End the program - after the question over a curve draft not stored,
    /// where the open window holds one (`App::quit_asked` in `app.rs`).
    Quit,
}

/// The four images, each made once; one that could not be made leaves the
/// icon as it was, and the tooltip still says the state.
struct Images {
    normal: Option<Icon>,
    warning: Option<Icon>,
    emergency: Option<Icon>,
    disconnected: Option<Icon>,
}

impl Images {
    fn new() -> Self {
        Self {
            normal: image_of(Badge::None),
            warning: image_of(Badge::Warning),
            emergency: image_of(Badge::Emergency),
            disconnected: image_of(Badge::Disconnected),
        }
    }

    fn of(&self, badge: Badge) -> Option<Icon> {
        match badge {
            Badge::None => self.normal.clone(),
            Badge::Warning => self.warning.clone(),
            Badge::Emergency => self.emergency.clone(),
            Badge::Disconnected => self.disconnected.clone(),
        }
    }
}

/// The tray icon and the entries of its menu that change.
pub(crate) struct Tray {
    icon: TrayIcon,
    images: Images,
    /// The first entry: not an action but an answer, the tooltip's line.
    readings: MenuItem,
    open: MenuItem,
    release: MenuItem,
    resume: MenuItem,
    autostart: CheckMenuItem,
    quit: MenuItem,
    /// The "Profil" submenu and its entries, rebuilt whenever the profiles
    /// change, so they are kept to be taken out again.
    profiles: Submenu,
    entries: Vec<CheckMenuItem>,
    /// The profiles the entries show, to put a tick back where it belongs.
    shown: Profiles,
    /// Whether the window behind it talks to the made-up service
    /// (`--mock`): its tooltip says so first ([`marked`]).
    made_up: bool,
}

impl std::fmt::Debug for Tray {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("Tray")
            .field("shown", &self.shown)
            .finish_non_exhaustive()
    }
}

impl Tray {
    /// Builds the tray icon and its menu, in the words `speech` says, with
    /// the tick for starting with Windows as Windows has it - and for a
    /// window against the made-up service (`made_up`) a tooltip that says so
    /// ([`marked`]).
    ///
    /// # Errors
    ///
    /// Why the icon could not be put into the notification area.
    pub(crate) fn build(
        speech: &Speech,
        starts_with_windows: bool,
        made_up: bool,
    ) -> Result<Self, String> {
        let host = speech.host();
        // The first entry is not an action but an answer. Right-clicking the
        // icon is the quickest way to one, and a menu that only offers to
        // open a window makes whoever asks open it to find out something the
        // icon knew.
        let readings = MenuItem::with_id(
            READINGS,
            tooltip(
                Standing::Disconnected,
                None,
                None,
                None,
                &Chosen::default(),
                speech,
            ),
            false,
            None,
        );
        let open = MenuItem::with_id(OPEN, host.open, true, None);
        // Empty and closed until the bridge has said which profiles there are.
        let profiles = Submenu::with_id(PROFILES, host.profile, false);
        // The way back to the safe state, one click from anywhere. Two entries
        // rather than one that changes its words: the frames do not say whether
        // the outputs are handed over, and an entry that guessed would offer
        // the wrong direction. Both are harmless to repeat: the service changes
        // nothing when asked for the state it is already in (`controls.rs` in
        // the service's handlers).
        //
        // No question first, decided on 2026-10-09: this is the direction
        // towards safety, and the way back is the entry right under it - as
        // the window does it too since ADR-0244. What came of it is said in
        // a notification (`App::hand_over`). Closed until the connection says
        // this session may operate.
        let release = MenuItem::with_id(RELEASE, host.release, false, None);
        let resume = MenuItem::with_id(RESUME, host.resume, false, None);
        // A registry that cannot be read is shown as off. The alternative - a
        // tick in a box nobody can verify - would be a claim about the
        // machine.
        let autostart =
            CheckMenuItem::with_id(AUTOSTART, host.autostart, true, starts_with_windows, None);
        let quit = MenuItem::with_id(QUIT, host.quit, true, None);
        let menu = Menu::new();
        menu.append_items(&[
            &readings,
            &PredefinedMenuItem::separator(),
            &open,
            &profiles,
            &PredefinedMenuItem::separator(),
            &release,
            &resume,
            &PredefinedMenuItem::separator(),
            &autostart,
            &PredefinedMenuItem::separator(),
            &quit,
        ])
        .map_err(|error| error.to_string())?;

        let images = Images::new();
        let mut builder = TrayIconBuilder::new()
            .with_id(shared::BRAND)
            .with_menu(Box::new(menu))
            // The menu belongs on the right button. The left one opens the
            // window, which is what clicking an icon means everywhere else.
            .with_menu_on_left_click(false)
            .with_tooltip(marked(shared::BRAND, made_up, host));
        // Without a connection until the bridge has one, which is the truth
        // at this moment: nothing has been heard from the service yet.
        if let Some(image) = images.of(Badge::Disconnected) {
            builder = builder.with_icon(image);
        }
        let icon = builder.build().map_err(|error| error.to_string())?;
        Ok(Self {
            icon,
            images,
            readings,
            open,
            release,
            resume,
            autostart,
            quit,
            profiles,
            entries: Vec::new(),
            shown: Profiles::default(),
            made_up,
        })
    }

    /// What a choice in the menu asks for; nothing for an entry that is not
    /// one of this menu's, or for the profile already in force.
    ///
    /// The entries tick themselves when chosen. A profile's tick goes back
    /// to what the service last said at once; the service's own word moves
    /// it once the switch has happened (`switch_profile`). The autostart's
    /// tick stands as the click left it, and is put back by
    /// [`Tray::set_autostart`] where the registry refuses.
    pub(crate) fn chosen(&self, event: &MenuEvent) -> Option<Choice> {
        let id = event.id.as_ref();
        match id {
            OPEN => Some(Choice::Open),
            QUIT => Some(Choice::Quit),
            RELEASE => Some(Choice::HandOver(true)),
            RESUME => Some(Choice::HandOver(false)),
            AUTOSTART => Some(Choice::Autostart(self.autostart.is_checked())),
            other => {
                let profile = other.strip_prefix(PROFILE_ENTRY)?;
                for entry in &self.entries {
                    let ticked = entry.id().as_ref().strip_prefix(PROFILE_ENTRY);
                    entry.set_checked(ticked.is_some() && ticked == self.shown.active.as_deref());
                }
                (self.shown.active.as_deref() != Some(profile))
                    .then(|| Choice::Profile(profile.to_owned()))
            }
        }
    }

    /// Shows what the bridge's side worked out.
    pub(crate) fn show(&mut self, shows: Shows) {
        match shows {
            Shows::Standing(standing) => {
                let Some(image) = self.images.of(standing.badge()) else {
                    return;
                };
                if let Err(error) = self.icon.set_icon(Some(image)) {
                    tracing::warn!(?standing, %error, "the tray image could not be changed");
                }
            }
            Shows::Readings(text) => {
                // Both, because they are read in different ways: the tooltip
                // when the pointer happens to pass, the menu when somebody
                // deliberately asks.
                let tip = marked(&text, self.made_up, crate::words::current().host());
                if let Err(error) = self.icon.set_tooltip(Some(&tip)) {
                    tracing::warn!(%error, "the tooltip could not be changed");
                }
                self.readings.set_text(text);
            }
            Shows::Profiles(profiles, may_switch) => self.show_profiles(profiles, may_switch),
            Shows::MayOperate(may_operate) => {
                self.release.set_enabled(may_operate);
                self.resume.set_enabled(may_operate);
            }
        }
    }

    /// Shows these profiles in the "Profil" submenu (`show_profiles`).
    fn show_profiles(&mut self, profiles: Profiles, may_switch: bool) {
        let choice = profile_choice(&profiles, may_switch, crate::words::current().host());
        for entry in self.entries.drain(..) {
            let _ = self.profiles.remove(&entry);
        }
        for (id, name, ticked) in &choice.entries {
            let entry =
                CheckMenuItem::with_id(format!("{PROFILE_ENTRY}{id}"), name, true, *ticked, None);
            match self.profiles.append(&entry) {
                Ok(()) => self.entries.push(entry),
                Err(error) => {
                    tracing::warn!(%error, "a profile could not be put in the menu");
                }
            }
        }
        self.profiles.set_text(&choice.title);
        self.profiles.set_enabled(choice.enabled);
        self.shown = profiles;
    }

    /// Puts the menu's words into the language now spoken (`retitle`).
    ///
    /// After the window has stored a new language. The entries keep their
    /// state - enabled, ticked - and change only their words; the profile
    /// submenu keeps its profiles and says its own line again. The readings
    /// line and the tooltip follow with the next frame, or with the next
    /// change of the connection where no frame comes.
    pub(crate) fn retitle(&self, speech: &Speech) {
        let host = speech.host();
        self.open.set_text(host.open);
        self.quit.set_text(host.quit);
        self.release.set_text(host.release);
        self.resume.set_text(host.resume);
        self.autostart.set_text(host.autostart);
        self.profiles.set_text(profile_title(&self.shown, host));
    }

    /// Ticks starting with Windows as the registry has it now: after a
    /// change the registry refused, and after the window changed it
    /// (`change_autostart`).
    pub(crate) fn set_autostart(&self, on: bool) {
        self.autostart.set_checked(on);
    }
}

/// The tooltip as the icon shows it: `text`, led by a line that says the
/// service is made up where the window behind it talks to the made-up one
/// (`--mock`) - its icon is the installed HardwareCockpit's, and the tooltip tells
/// the two apart. First, so that the cut at 128 characters
/// (`set_tooltip` in `tray-icon` 0.26.1) never takes it.
pub(crate) fn marked(text: &str, made_up: bool, host: &Host) -> String {
    if made_up {
        format!("{}\n{text}", host.made_up)
    } else {
        text.to_owned()
    }
}

/// The image for a state's badge: the program's icon for none, the state's
/// own file for the others - each at [`TRAY_PIXELS`]. One that cannot be
/// made is said in the log and left out.
fn image_of(badge: Badge) -> Option<Icon> {
    let file = match badge {
        Badge::None => NORMAL_ICON,
        Badge::Warning => WARNING_ICON,
        Badge::Emergency => EMERGENCY_ICON,
        Badge::Disconnected => DISCONNECTED_ICON,
    };
    let Some(image) = entry_of(file, TRAY_PIXELS) else {
        tracing::warn!(?badge, "a tray image has no picture of the tray's size");
        return None;
    };
    match hwcockpit_platform::desktop::icon::from_image(image, TRAY_PIXELS) {
        // Owned by the icon from here, which gives it back to Windows when
        // it is dropped (`Icon::from_handle` in `tray-icon` 0.26.1).
        Ok(handle) => Some(Icon::from_handle(handle)),
        Err(problem) => {
            tracing::warn!(?badge, problem = %problem, "a tray image could not be read");
            None
        }
    }
}

/// The bytes of the image of an `.ico` file that is `side` pixels wide: its
/// directory lists each image's width, length and place after a header of
/// six bytes, sixteen bytes an image, a width of 0 meaning 256
/// (`ICONDIRENTRY`). None where the file holds no such image, or says more
/// than it holds.
fn entry_of(file: &[u8], side: u32) -> Option<&[u8]> {
    let count = u16::from_le_bytes([*file.get(4)?, *file.get(5)?]);
    (0..usize::from(count)).find_map(|index| {
        let entry = file.get(6 + 16 * index..6 + 16 * (index + 1))?;
        let width = match entry[0] {
            0 => 256,
            edge => u32::from(edge),
        };
        if width != side {
            return None;
        }
        let length = u32::from_le_bytes([entry[8], entry[9], entry[10], entry[11]]);
        let place = u32::from_le_bytes([entry[12], entry[13], entry[14], entry[15]]);
        let start = usize::try_from(place).ok()?;
        let end = start.checked_add(usize::try_from(length).ok()?)?;
        file.get(start..end)
    })
}

/// Who asked for a close of the window.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Closer {
    /// The frame's button, Alt+F4, the taskbar: somebody at the machine.
    Person,
    /// `hwcockpit window hide` (ADR-0027).
    Command,
}

/// Who asked for the close requests of the window, one at a time.
///
/// Kept apart from the window so the bookkeeping can be tested without one. A
/// close request is not yet a close: the window may keep standing over an
/// unsaved curve draft and go only at a later request - so what counts is who
/// asked *last* before it went, not who asked first.
#[derive(Debug, Default)]
pub(crate) struct Closers {
    /// The command line has asked, and its close request has not come yet.
    command_pending: bool,
    /// Who asked for the latest close request; nobody before the first.
    last: Option<Closer>,
}

impl Closers {
    /// The command line is about to ask for a close.
    pub(crate) fn command(&mut self) {
        self.command_pending = true;
    }

    /// A close request arrived: the command line's, if it said it would ask,
    /// and a person's otherwise. Nothing else in this program closes the
    /// window by request - "Beenden" ends without one.
    pub(crate) fn requested(&mut self) {
        let closer = if self.command_pending {
            Closer::Command
        } else {
            Closer::Person
        };
        self.command_pending = false;
        self.last = Some(closer);
    }

    /// The window is gone: who asked for it, and the slate is clean for the
    /// next window. Also what "Beenden" calls, so that the program's end is
    /// never explained as a close.
    pub(crate) fn gone(&mut self) -> Option<Closer> {
        self.command_pending = false;
        self.last.take()
    }
}

/// Whether the window that just went is the occasion for the hint.
///
/// Only a close a person asked for, and only while the hint has not gone
/// out. Nobody's close - a window gone without a request this process saw -
/// is no occasion either: the hint answers "where did it go?", and only the
/// person who closed it asks that.
pub(crate) const fn hint_due(closer: Option<Closer>, shown: bool) -> bool {
    matches!(closer, Some(Closer::Person)) && !shown
}

/// Whether a temperature may be named the machine's warmest (ADR-0159), as the
/// window's system state decides it (`warmest_of`).
///
/// - A custom sensor is not: it is worked out from others (ADR-0022), as in
///   the window. Until 2026-10-17 the tray counted them.
/// - A sensor that is not the board chip's is.
/// - A board temperature is where it is chosen. Where nobody has chosen, the
///   window's first choice decides, by the rule of `doubt_of` on this reading
///   alone - the tray keeps no hour: not at 100 °C or above, not below 10 °C,
///   and not a fan channel's copy of an input (`temp/fan<n>`). The test
///   machine's SYSTIN read 112 °C with no thermistor on it and was the tray's
///   warmest value until then.
fn may_be_warmest(id: &str, celsius: f64, chosen: &Chosen) -> bool {
    if id.starts_with("custom/") {
        return false;
    }
    if !id.starts_with("lpc/") {
        return true;
    }
    if let Some(overview) = &chosen.overview {
        return overview.iter().any(|picked| picked == id);
    }
    let fan_source = id.contains("/temp/")
        && id
            .rsplit('/')
            .next()
            .is_some_and(|last| last.starts_with("fan"));
    !fan_source && (10.0..100.0).contains(&celsius)
}

/// What the tray icon says when the pointer rests on it.
///
/// Short on purpose: Windows gives a tooltip little room, and a line nobody
/// finishes reading is a line that was not worth writing. The state comes
/// first where there is one to say (ADR-0106: the icon's badge in words), then
/// the profile, as in `mockups/tray.html`: it is the one thing on the line
/// that a person chose.
///
/// In the language and the unit `speech` names: the temperature is carried
/// in °C and shown in the unit chosen.
pub(crate) fn tooltip(
    standing: Standing,
    layout: Option<&Layout>,
    frame: Option<&Frame>,
    profile: Option<&str>,
    chosen: &Chosen,
    speech: &Speech,
) -> String {
    let words = speech.host();
    let brand = shared::BRAND;
    let (Some(layout), Some(frame)) = (layout, frame) else {
        return format!("{brand} – {}", words.not_connected);
    };

    // Named, not only measured: "68 °C" leaves open whether the processor or a
    // drive is that warm, and the answer decides whether it matters. The first
    // of two equal readings keeps the name, so the line does not flicker
    // between them. Only what may be the warmest (`may_be_warmest`), under the
    // name given to it where it has one - as the window's system state.
    let mut warmest: Option<(&str, f64)> = None;
    for (index, sensor) in layout.sensors.iter().enumerate() {
        if sensor.kind != "temperature" {
            continue;
        }
        if let Some(Some(value)) = frame.s.get(index)
            && may_be_warmest(&sensor.id, *value, chosen)
            && warmest.is_none_or(|(_, known)| *value > known)
        {
            let name = chosen
                .names
                .get(&sensor.id)
                .map(|given| given.trim())
                .filter(|given| !given.is_empty())
                .unwrap_or(sensor.name.as_str());
            warmest = Some((name, *value));
        }
    }

    // The busiest control rather than an average: what a person wants to know
    // is whether anything is working hard, and an average hides exactly that.
    // A control with its hardware has no duty HardwareCockpit knows (ADR-0025).
    let busiest = frame
        .c
        .iter()
        .filter_map(|(duty, _)| *duty)
        .fold(None::<f32>, |known, duty| {
            Some(known.map_or(duty, |value| value.max(duty)))
        });

    let values = match (warmest, busiest) {
        (Some((name, temperature)), Some(duty)) => format!(
            "{name} {}, {} {duty:.0} %",
            whole_temperature(speech, temperature),
            words.fan
        ),
        (Some((name, temperature)), None) => {
            format!("{name} {}", whole_temperature(speech, temperature))
        }
        (None, Some(duty)) => format!("{} {duty:.0} %", words.fan),
        (None, None) => words.no_readings.to_owned(),
    };
    let lead: Vec<&str> = standing.word(words).into_iter().chain(profile).collect();
    if lead.is_empty() {
        format!("{brand} – {values}")
    } else {
        format!("{brand} – {} · {values}", lead.join(" · "))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::standing::Urgent;
    use crate::words::locale::Locale;
    use hwcockpit_ipc::{ControlInfo, SensorInfo};

    /// German in °C, which every test below reads unless it says otherwise.
    fn german() -> Speech {
        Speech::new(Locale::restore(Some("de"), None, "de-DE"))
    }

    /// The tray and the window's command ask for the same two methods, and
    /// each direction for its own.
    #[test]
    fn the_hand_over_asks_for_the_method_of_its_direction() {
        assert_eq!(handover_method(true), "controls.release_all");
        assert_eq!(handover_method(false), "controls.resume");
    }

    /// ADR-0244: what the menu's hand-over came to - the receipt of each
    /// direction, and a failure titled by its direction with its reason.
    #[test]
    fn the_hand_over_s_notice_is_the_receipt_or_the_failure_and_why() {
        let speech = german();
        let host = speech.host();
        let words = &host.handed;
        assert_eq!(
            handed_notice(true, Ok(()), host),
            (words.released, words.released_body)
        );
        assert_eq!(
            handed_notice(false, Ok(()), host),
            (words.resumed, words.resumed_body)
        );
        for (code, why) in [
            (FailureCode::Unauthorized, words.unauthorized),
            (FailureCode::Unreachable, words.unreachable),
            (FailureCode::Timeout, words.timeout),
            (FailureCode::ProtocolError, words.refused),
            (FailureCode::InternalError, words.refused),
        ] {
            assert_eq!(
                handed_notice(true, Err(code), host),
                (words.not_released, why),
                "{code:?}"
            );
            assert_eq!(
                handed_notice(false, Err(code), host),
                (words.not_resumed, why),
                "{code:?}"
            );
        }
    }

    /// The hint goes out on a person's first close, and on nothing else.
    #[test]
    fn the_hint_comes_on_a_person_s_first_close_only() {
        assert!(hint_due(Some(Closer::Person), false), "the first close");
        assert!(
            !hint_due(Some(Closer::Person), true),
            "told once, never again"
        );
        assert!(
            !hint_due(Some(Closer::Command), false),
            "`hwcockpit window hide` is typed by somebody who knows"
        );
        assert!(
            !hint_due(None, false),
            "a window gone without a close request - none to explain"
        );
    }

    /// A start with `--minimized` builds no window, so nothing asks for a
    /// close: whatever the process is asked afterwards, nobody closed
    /// anything.
    #[test]
    fn a_start_into_the_tray_closed_nothing() {
        let mut closers = Closers::default();
        assert_eq!(closers.gone(), None);
        assert!(!hint_due(closers.gone(), false));
    }

    #[test]
    fn a_close_request_is_a_person_s_unless_the_command_line_said_so() {
        let mut closers = Closers::default();
        closers.requested();
        assert_eq!(closers.gone(), Some(Closer::Person));

        closers.command();
        closers.requested();
        assert_eq!(closers.gone(), Some(Closer::Command));
        assert_eq!(closers.gone(), None, "a window goes once");
    }

    /// The window held back for a curve draft: what counts is who asked last
    /// before it went.
    #[test]
    fn the_last_close_request_before_the_window_went_counts() {
        let mut closers = Closers::default();
        closers.command();
        closers.requested();
        // Kept open over a draft; later the person closes it themselves.
        closers.requested();
        assert_eq!(
            closers.gone(),
            Some(Closer::Person),
            "the command line's word covers its own request and no later one"
        );

        closers.requested();
        closers.command();
        closers.requested();
        assert_eq!(closers.gone(), Some(Closer::Command));
    }

    /// "Beenden" forgets a close request the window held back, so the
    /// program's end is never explained as a close.
    #[test]
    fn forgetting_leaves_no_closer_behind() {
        let mut closers = Closers::default();
        closers.requested();
        let _ = closers.gone();
        assert!(!hint_due(closers.gone(), false));
    }

    fn sensor(id: &str, kind: &str, name: &str) -> SensorInfo {
        SensorInfo {
            wiring: None,
            id: id.to_owned(),
            kind: kind.to_owned(),
            name: name.to_owned(),
            trust: None,
        }
    }

    fn layout() -> Layout {
        Layout {
            layout: 1,
            sensors: vec![
                sensor("lpc/x/temp/0", "temperature", "CPUTIN"),
                sensor("lpc/x/fan/0", "speed", "CPU-Lüfter"),
                sensor("lpc/x/temp/1", "temperature", "SYSTIN"),
            ],
            controls: vec![ControlInfo {
                id: "lpc/x/control/0".to_owned(),
                name: "CPU".to_owned(),
                min_duty: 20.0,
                supports_zero: true,
                stopping_needs_release: false,
                no_firmware_automatic: false,
                writable: false,
                trust: None,
                writing: None,
                tachometer: None,
            }],
        }
    }

    fn frame(values: Vec<Option<f64>>, duties: Vec<(Option<f32>, String)>) -> Frame {
        Frame {
            seq: 1,
            t: 0,
            layout: 1,
            s: values,
            c: duties,
            q: vec![],
            h: vec![],
        }
    }

    #[test]
    fn without_a_connection_it_says_so() {
        // Better than a stale number: a tooltip that still shows 47 °C after
        // the service stopped is worse than one that admits nothing is known.
        assert_eq!(
            tooltip(
                Standing::Disconnected,
                None,
                None,
                None,
                &Chosen::default(),
                &german()
            ),
            "HardwareCockpit – nicht verbunden"
        );
        assert_eq!(
            tooltip(
                Standing::Disconnected,
                None,
                None,
                Some("Leise"),
                &Chosen::default(),
                &german()
            ),
            "HardwareCockpit – nicht verbunden",
            "a profile nobody can see in force is not news"
        );
    }

    #[test]
    fn it_shows_the_warmest_sensor_and_the_busiest_fan() {
        // Not the first or an average: what a person wants from a glance is
        // whether anything is hot and whether anything is working hard.
        let text = tooltip(
            Standing::Normal,
            Some(&layout()),
            Some(&frame(
                vec![Some(41.0), Some(900.0), Some(67.5)],
                vec![
                    (Some(30.0), "curve".to_owned()),
                    (Some(80.0), "curve".to_owned()),
                    (None, "hardware".to_owned()),
                ],
            )),
            None,
            &Chosen::default(),
            &german(),
        );
        assert_eq!(text, "HardwareCockpit – SYSTIN 68 °C, Lüfter 80 %");
    }

    #[test]
    fn a_speed_is_never_mistaken_for_a_temperature() {
        // The tachometer sits between the two temperatures on purpose: a
        // tooltip that read position instead of kind would report 900 °C.
        let text = tooltip(
            Standing::Normal,
            Some(&layout()),
            Some(&frame(vec![Some(41.0), Some(900.0), None], vec![])),
            None,
            &Chosen::default(),
            &german(),
        );
        assert_eq!(text, "HardwareCockpit – CPUTIN 41 °C");
    }

    #[test]
    fn a_machine_with_nothing_to_report_says_that_too() {
        let text = tooltip(
            Standing::Normal,
            Some(&layout()),
            Some(&frame(vec![None, None, None], vec![])),
            None,
            &Chosen::default(),
            &german(),
        );
        assert_eq!(text, "HardwareCockpit – keine Messwerte");
    }

    #[test]
    fn readings_that_are_missing_do_not_count_as_zero() {
        // A sensor that said nothing must not pull the warmest value down.
        let text = tooltip(
            Standing::Normal,
            Some(&layout()),
            Some(&frame(vec![None, None, Some(55.0)], vec![])),
            None,
            &Chosen::default(),
            &german(),
        );
        assert_eq!(text, "HardwareCockpit – SYSTIN 55 °C");
    }

    /// The profile a person chose comes first, as in the mockup.
    #[test]
    fn the_profile_in_force_leads_the_line() {
        let text = tooltip(
            Standing::Normal,
            Some(&layout()),
            Some(&frame(
                vec![Some(41.0), None, None],
                vec![(Some(35.0), "curve".to_owned())],
            )),
            Some("Leise"),
            &Chosen::default(),
            &german(),
        );
        assert_eq!(text, "HardwareCockpit – Leise · CPUTIN 41 °C, Lüfter 35 %");
    }

    /// The badge in words, ahead of the profile (ADR-0106): the colour of the
    /// icon is never all of it.
    #[test]
    fn the_state_leads_the_line_where_there_is_one() {
        let readings = frame(
            vec![Some(97.0), None, None],
            vec![(Some(100.0), "emergency".to_owned())],
        );
        assert_eq!(
            tooltip(
                Standing::Emergency,
                Some(&layout()),
                Some(&readings),
                Some("Leise"),
                &Chosen::default(),
                &german(),
            ),
            "HardwareCockpit – Notfall · Leise · CPUTIN 97 °C, Lüfter 100 %"
        );
        assert_eq!(
            tooltip(
                Standing::Limited,
                Some(&layout()),
                Some(&readings),
                None,
                &Chosen::default(),
                &german()
            ),
            "HardwareCockpit – Eingeschränkt · CPUTIN 97 °C, Lüfter 100 %"
        );
    }

    /// A high alarm is named in the tooltip, not counted (ADR-0114).
    #[test]
    fn a_high_alarm_leads_the_line_by_its_name() {
        let readings = frame(
            vec![Some(41.0), None, None],
            vec![(Some(35.0), "curve".to_owned())],
        );
        assert_eq!(
            tooltip(
                Standing::Alarm {
                    urgent: Urgent::PumpStopped,
                    cleared: false,
                },
                Some(&layout()),
                Some(&readings),
                Some("Leise"),
                &Chosen::default(),
                &german(),
            ),
            "HardwareCockpit – Pumpe steht still · Leise · CPUTIN 41 °C, Lüfter 35 %"
        );
        assert_eq!(
            tooltip(
                Standing::Acknowledged(Urgent::SourceLost),
                Some(&layout()),
                Some(&readings),
                None,
                &Chosen::default(),
                &german(),
            ),
            "HardwareCockpit – Notfallregel ohne Messwert · CPUTIN 41 °C, Lüfter 35 %"
        );
    }

    /// Fahrenheit is a way of showing the reading: the warmest sensor is still
    /// found in °C, and only the number on the line is converted.
    #[test]
    fn the_tooltip_shows_the_unit_chosen() {
        let text = tooltip(
            Standing::Normal,
            Some(&layout()),
            Some(&frame(
                vec![Some(41.0), Some(900.0), Some(67.5)],
                vec![(Some(80.0), "curve".to_owned())],
            )),
            None,
            &Chosen::default(),
            &Speech::new(Locale::restore(Some("de"), Some("fahrenheit"), "de-DE")),
        );
        assert_eq!(text, "HardwareCockpit – SYSTIN 154 °F, Lüfter 80 %");
    }

    /// A window against the made-up service says so first in its icon's
    /// tooltip, in the language spoken, the readings on the line under it;
    /// the installed window's tooltip is the readings alone.
    #[test]
    fn the_made_up_service_s_icon_says_so_first() {
        let readings = "HardwareCockpit – SYSTIN 41 °C, Lüfter 80 %";
        let german = german();
        assert_eq!(marked(readings, false, german.host()), readings);
        assert_eq!(
            marked(readings, true, german.host()),
            "Erfundener Dienst (--mock)\nHardwareCockpit – SYSTIN 41 °C, Lüfter 80 %"
        );
        let english = Speech::new(Locale::restore(Some("en"), None, "en-GB"));
        assert!(
            marked("HardwareCockpit – not connected", true, english.host())
                .starts_with("Made-up service (--mock)\n")
        );
    }

    /// The three images the build script makes are there, hold a picture of
    /// the tray's size, and Windows makes an icon of each - as does the
    /// program's own icon of the picture of that size it holds, so that
    /// Windows scales none of the four and they are drawn alike.
    #[test]
    fn every_state_image_is_an_icon_of_the_tray_s_size() {
        for file in [NORMAL_ICON, WARNING_ICON, EMERGENCY_ICON, DISCONNECTED_ICON] {
            let image = entry_of(file, TRAY_PIXELS).expect("a picture of 16 px");
            // A PNG, whose header says its width and height at bytes 16 to 24.
            assert_eq!(&image[..8], b"\x89PNG\r\n\x1a\n");
            let width = u32::from_be_bytes([image[16], image[17], image[18], image[19]]);
            let height = u32::from_be_bytes([image[20], image[21], image[22], image[23]]);
            assert_eq!((width, height), (TRAY_PIXELS, TRAY_PIXELS));
        }
        for badge in [
            Badge::None,
            Badge::Warning,
            Badge::Emergency,
            Badge::Disconnected,
        ] {
            assert!(image_of(badge).is_some(), "{badge:?}");
        }
    }

    /// A directory that names more than the file holds finds nothing, rather
    /// than reading past its end.
    #[test]
    fn an_icon_file_that_says_more_than_it_holds_has_no_picture() {
        assert_eq!(entry_of(&[], TRAY_PIXELS), None);
        let mut cut = WARNING_ICON.to_vec();
        cut.truncate(100);
        assert_eq!(entry_of(&cut, TRAY_PIXELS), None);
        assert_eq!(entry_of(WARNING_ICON, 32), None, "no picture of 32 px");
    }

    /// An input with no thermistor on it is not the tray's warmest value
    /// (ADR-0159): by the window's rule while nothing is chosen, by the choice
    /// once something is.
    #[test]
    fn only_a_board_temperature_that_can_be_right_is_the_warmest() {
        let none = Chosen::default();
        assert!(
            !may_be_warmest("lpc/nct6779d/temp/0", 112.0, &none),
            "SYSTIN on the test machine"
        );
        assert!(
            !may_be_warmest("lpc/nct6779d/temp/5", 2.0, &none),
            "AUXTIN3"
        );
        assert!(
            !may_be_warmest("lpc/nct6779d/temp/fan0", 46.5, &none),
            "a copy"
        );
        assert!(may_be_warmest("lpc/nct6779d/temp/1", 44.0, &none), "CPUTIN");
        assert!(may_be_warmest("cpu/0/temp/package", 101.0, &none));
        assert!(!may_be_warmest("custom/avg", 50.0, &none));

        let chosen = Chosen {
            overview: Some(vec!["lpc/nct6779d/temp/0".to_owned()]),
            names: std::collections::BTreeMap::new(),
        };
        assert!(
            may_be_warmest("lpc/nct6779d/temp/0", 112.0, &chosen),
            "chosen"
        );
        assert!(
            !may_be_warmest("lpc/nct6779d/temp/1", 44.0, &chosen),
            "not chosen"
        );
    }

    fn three_profiles(active: Option<&str>) -> Profiles {
        Profiles {
            all: vec![
                ("leise".to_owned(), "Leise".to_owned()),
                ("ausgewogen".to_owned(), "Ausgewogen".to_owned()),
                ("leistung".to_owned(), "Leistung".to_owned()),
            ],
            active: active.map(str::to_owned),
            ..Profiles::default()
        }
    }

    #[test]
    fn the_submenu_names_the_profile_in_force_and_ticks_it() {
        let choice = profile_choice(&three_profiles(Some("ausgewogen")), true, german().host());
        assert_eq!(choice.title, "Profil: Ausgewogen");
        assert!(choice.enabled);
        let ticked: Vec<&str> = choice
            .entries
            .iter()
            .filter(|(_, _, ticked)| *ticked)
            .map(|(id, _, _)| id.as_str())
            .collect();
        assert_eq!(ticked, ["ausgewogen"]);
    }

    /// Closed where a click could not work - and still saying which profile
    /// is in force, which is worth knowing either way.
    #[test]
    fn the_submenu_is_closed_without_the_right_or_a_choice() {
        let host = german().host();
        let without_right = profile_choice(&three_profiles(Some("leise")), false, host);
        assert!(!without_right.enabled);
        assert_eq!(without_right.title, "Profil: Leise");

        let one = Profiles {
            all: vec![("standard".to_owned(), "Standard".to_owned())],
            active: Some("standard".to_owned()),
            ..Profiles::default()
        };
        assert!(
            !profile_choice(&one, true, host).enabled,
            "one profile is not a choice"
        );

        let none = profile_choice(&Profiles::default(), true, host);
        assert!(!none.enabled);
        assert_eq!(none.title, "Profil");
    }
}
